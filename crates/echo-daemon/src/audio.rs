//! 前台应用是否正在出声：后台线程定时用 WASAPI 峰值表查询默认输出设备上的活动音频会话。
//!
//! 有些播放器（窗口化的 PotPlayer、Firefox 等）既不进入系统媒体控制（GSMTC），
//! 也不注册媒体会话，单靠前台全屏判断会漏。只要前台进程在往扬声器输出声音，
//! 就说明用户正在看/听它，不判离开。

use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::core::Interface;

use crate::idle::Source;

struct Audible {
    at: Option<Instant>,
    pids: Vec<u32>,
    /// 小写的会话标识（通常含 exe 路径，用来匹配浏览器音频子进程）
    labels: Vec<String>,
}

static SNAP: OnceLock<Mutex<Audible>> = OnceLock::new();
static STARTED: Once = Once::new();

/// 启动后台轮询线程（只启动一次）。
pub fn start() {
    STARTED.call_once(|| {
        let _ = SNAP.set(Mutex::new(Audible {
            at: None,
            pids: Vec::new(),
            labels: Vec::new(),
        }));
        let _ = std::thread::Builder::new()
            .name("echo-audio".into())
            .spawn(|| {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                loop {
                    let snap = unsafe { probe() };
                    if let Some(slot) = SNAP.get()
                        && let Ok(mut a) = slot.lock()
                    {
                        match snap {
                            Some((pids, labels)) => {
                                a.at = Some(Instant::now());
                                a.pids = pids;
                                a.labels = labels;
                            }
                            None => a.at = None,
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1200));
                }
            });
    });
}

/// 前台应用此刻是否在输出声音（快照 5 秒内有效）。
pub fn foreground_audible(source: &Source) -> bool {
    let Some(slot) = SNAP.get() else {
        return false;
    };
    let Ok(a) = slot.lock() else {
        return false;
    };
    let Some(at) = a.at else {
        return false;
    };
    if at.elapsed() > Duration::from_secs(5) {
        return false;
    }
    if a.pids.contains(&source.pid()) {
        return true;
    }
    let exe = source.exe();
    a.labels.iter().any(|l| l.contains(exe))
}

unsafe fn probe() -> Option<(Vec<u32>, Vec<String>)> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    let sessions = unsafe { manager.GetSessionEnumerator() }.ok()?;
    let count = unsafe { sessions.GetCount() }.ok()?;
    let mut pids = Vec::new();
    let mut labels = Vec::new();
    for i in 0..count {
        let Ok(ctrl) = (unsafe { sessions.GetSession(i) }) else {
            continue;
        };
        // 只有活动状态且峰值 > 0 的会话才算正在出声。
        if unsafe { ctrl.GetState() }
            .map(|s| s != AudioSessionStateActive)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(meter) = ctrl.cast::<IAudioMeterInformation>() else {
            continue;
        };
        if unsafe { meter.GetPeakValue() }.unwrap_or(0.0) <= 0.0005 {
            continue;
        }
        let Ok(c2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        if let Ok(pid) = unsafe { c2.GetProcessId() }
            && pid != 0
        {
            pids.push(pid);
        }
        if let Ok(pw) = unsafe { c2.GetSessionIdentifier() }
            && !pw.0.is_null()
        {
            let mut len = 0usize;
            while unsafe { *pw.0.add(len) } != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pw.0, len) });
            unsafe { CoTaskMemFree(Some(pw.0 as *const _)) };
            labels.push(s.to_lowercase());
        }
    }
    Some((pids, labels))
}
