//! 空闲检测：`GetLastInputInfo`；仅允许前台视频、全屏应用和演示延长计时。
//!
//! 豁免条件（任一满足即不判离开）：
//! - 用户把应用加进了「不判离开」名单（config.toml 的 idle_exempt_apps）；
//! - 前台窗口铺满整块显示器且不是普通最大化窗口（全屏游戏、演示、浏览器 F11 视频等）；
//! - 系统媒体控制里，前台应用的会话正在播放（视频或音频都算）；
//! - 前台应用正在输出声音（WASAPI 会话峰值 > 0，见 crate::audio）。

use std::cell::OnceCell;
use std::sync::OnceLock;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as MediaManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetShellWindow, GetWindowRect, IsIconic, IsZoomed,
};

/// 最后一次输入的 unix 秒（整个会话范围，包括管理员窗口的输入）。
pub fn last_input_ts(now: i64) -> i64 {
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return now;
    }
    let idle_ms = unsafe { GetTickCount() }.wrapping_sub(lii.dwTime);
    now - (idle_ms / 1000) as i64
}

// 仅取播放状态、媒体类型和应用标识，不请求曲名、网址或窗口标题。
static MEDIA: OnceLock<MediaManager> = OnceLock::new();

pub fn init_media() {
    // 不阻塞窗口线程。旧版系统或无权限时退回键鼠和全屏判断。
    if let Ok(request) = MediaManager::RequestAsync() {
        let _ = request.when(|result| {
            if let Ok(manager) = result {
                let _ = MEDIA.set(manager);
            }
        });
    }
    crate::audio::start();
}

pub struct Source {
    pid: u32,
    exe: String,
    id: OnceCell<Option<String>>,
}

impl Source {
    pub fn new(pid: u32, exe: &str) -> Self {
        Self {
            pid,
            exe: exe.to_ascii_lowercase(),
            id: OnceCell::new(),
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// 小写的 exe 名（如 `chrome.exe`）。
    pub fn exe(&self) -> &str {
        &self.exe
    }

    fn matches(&self, source: &str) -> bool {
        same_source(
            source,
            &self.exe,
            self.id.get_or_init(|| app_id(self.pid)).as_deref(),
        )
    }
}

fn app_id(pid: u32) -> Option<String> {
    let h =
        crate::win::OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
    if !h.is_valid() {
        return None;
    }
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    (unsafe { GetApplicationUserModelId(h.0, &mut len, buf.as_mut_ptr()) } == 0)
        .then(|| crate::win::from_wide(&buf))
}

fn same_source(source: &str, exe: &str, id: Option<&str>) -> bool {
    if source.is_empty() {
        return false;
    }
    // 传统桌面程序可能只公开 exe 名或浏览器的注册标识。
    source.eq_ignore_ascii_case(exe)
        || id.is_some_and(|v| v.eq_ignore_ascii_case(source))
        || matches!(
            (exe, source),
            ("chrome.exe", "Chrome") | ("msedge.exe", "MSEdge") | ("firefox.exe", "Firefox")
        )
}

fn fullscreen(hwnd: HWND) -> bool {
    let mut rect = RECT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetWindowRect(hwnd, &mut rect) == 0
        {
            return false;
        }
    }
    let m = info.rcMonitor;
    rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
}

/// `listed`：前台应用在用户的「不判离开」名单里。
pub fn idle_exempt(hwnd: HWND, foreground: &Source, listed: bool) -> bool {
    if hwnd.is_null()
        || unsafe {
            hwnd != GetForegroundWindow() || hwnd == GetShellWindow() || IsIconic(hwnd) != 0
        }
    {
        return false;
    }
    if listed {
        return true;
    }
    // 铺满整块显示器的非最大化窗口：全屏游戏、放映、浏览器 F11 视频、全屏播放器。
    // 普通最大化窗口（IsZoomed）不算，避免任务栏自动隐藏时整个桌面都被当成全屏。
    if fullscreen(hwnd) && unsafe { IsZoomed(hwnd) == 0 } {
        return true;
    }
    // 系统媒体控制：前台应用正在播放（视频、音频或类型未知都算）。
    if let Some(sessions) = MEDIA.get().and_then(|m| m.GetSessions().ok()) {
        for session in sessions {
            let Ok(info) = session.GetPlaybackInfo() else {
                continue;
            };
            if info.PlaybackStatus() != Ok(Playback::Playing) {
                continue;
            }
            let Ok(source) = session.SourceAppUserModelId() else {
                continue;
            };
            if foreground.matches(&source.to_string_lossy()) {
                return true;
            }
        }
    }
    // 系统媒体控制没登记（例如窗口化播放器、Firefox）：直接看前台进程有没有在出声。
    crate::audio::foreground_audible(foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_media_cannot_exempt_an_unrelated_app() {
        assert!(!same_source("Chrome", "code.exe", None));
        assert!(!same_source("music.exe", "music.exe.bak", None));
        assert!(same_source("Chrome", "chrome.exe", None));
        assert!(same_source("PLAYER.EXE", "player.exe", None));
        assert!(same_source(
            "Package!Player",
            "host.exe",
            Some("Package!Player")
        ));
    }
}
