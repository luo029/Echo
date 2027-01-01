//! 键盘统计页：按键热力图、快捷键排行、24 小时分布、鼠标合计。
//!
//! 隐私：这里读的都是「小时 × 键码」「天 × 白名单快捷键」的计数，没有顺序，无法还原输入。

use rusqlite::Connection;
use time::Date;

use super::{input_totals, key_counts, keys_by_local_hour, shortcut_counts};
use crate::daytime::{self, DayStart, TimeZone};
use crate::db::Result;
use crate::model::{InputCounts, TimeRange};

/// 热力图上的一个键。`level` 0–4：0 = 没按过，其余按最热那个键的比例分档。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyHeat {
    pub vk: u16,
    pub count: i64,
    /// 占全部按键的比例（0–1）
    pub share: f64,
    pub level: u8,
}

/// 鼠标分区。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseSummary {
    pub lclick: i64,
    pub rclick: i64,
    pub mclick: i64,
    pub scroll: i64,
    pub mouse_mm: i64,
}

impl MouseSummary {
    pub fn from_counts(c: &InputCounts) -> Self {
        MouseSummary {
            lclick: c.lclick,
            rclick: c.rclick,
            mclick: c.mclick,
            scroll: c.scroll,
            mouse_mm: c.mouse_mm,
        }
    }

    pub fn clicks(&self) -> i64 {
        self.lclick + self.rclick + self.mclick
    }

    pub fn meters(&self) -> f64 {
        self.mouse_mm as f64 / 1000.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyboardSummary {
    pub imported: crate::migration::HistoricalInput,
    pub range: TimeRange,
    /// 总按键数（input_minute，排除应用不计）
    pub total_keys: i64,
    /// 热力图，按次数降序
    pub keys: Vec<KeyHeat>,
    /// 快捷键排行，按次数降序
    pub shortcuts: Vec<(String, i64)>,
    /// 0–23 时的按键数
    pub hourly: [i64; 24],
    pub mouse: MouseSummary,
    /// 区间内每分钟的按键数 `(minute_ts, keys)`，已跨应用合并、按时间升序
    pub minute_keys: Vec<(i64, i64)>,
    /// 由 [`minute_keys`](Self::minute_keys) 算出的打字速度
    pub typing: TypingSpeed,
}

/// 每分钟至少按这么多键，这一分钟才算在「打字」。
pub const TYPING_MIN_KEYS: i64 = 10;

/// 打字速度（按键/分钟）：只统计活跃的打字分钟。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TypingSpeed {
    /// 活跃打字分钟的平均按键数/分钟
    pub avg_per_min: f64,
    /// 单分钟最多按键数
    pub peak_per_min: i64,
    /// 峰值所在的分钟（unix 秒，分钟起点）
    pub peak_ts: Option<i64>,
    /// 活跃打字分钟数（每分钟按键数 ≥ [`TYPING_MIN_KEYS`]）
    pub active_minutes: i64,
}

/// 由 `(minute_ts, keys)` 列表（同一分钟已合并）计算打字速度。
pub fn typing_speed(minutes: &[(i64, i64)]) -> TypingSpeed {
    let mut active = 0i64;
    let mut sum = 0i64;
    let mut peak = 0i64;
    let mut peak_ts = None;
    for &(ts, keys) in minutes {
        if keys >= TYPING_MIN_KEYS {
            active += 1;
            sum += keys;
        }
        if keys > peak {
            peak = keys;
            peak_ts = Some(ts);
        }
    }
    TypingSpeed {
        avg_per_min: if active > 0 {
            sum as f64 / active as f64
        } else {
            0.0
        },
        peak_per_min: peak,
        peak_ts,
        active_minutes: active,
    }
}

/// 区间内每分钟按键数（跨应用合并，按时间升序）。
fn minute_keys(conn: &Connection, range: TimeRange) -> Result<Vec<(i64, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT minute_ts, SUM(keys) AS n FROM input_minute
         WHERE minute_ts >= ?1 AND minute_ts < ?2
         GROUP BY minute_ts HAVING n > 0 ORDER BY minute_ts",
    )?;
    let rows = stmt.query_map([range.start, range.end], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

/// 把 `(vk, count)` 列表转成热力图数据。
pub fn to_heat(counts: &[(u16, i64)]) -> Vec<KeyHeat> {
    let total: i64 = counts.iter().map(|c| c.1).sum();
    let max = counts.iter().map(|c| c.1).max().unwrap_or(0);
    counts
        .iter()
        .map(|&(vk, count)| KeyHeat {
            vk,
            count,
            share: if total > 0 {
                count as f64 / total as f64
            } else {
                0.0
            },
            level: super::period::heat_level(count, max),
        })
        .collect()
}

/// 区间内按 vk 的热力图数据。
pub fn key_heatmap(conn: &Connection, range: TimeRange) -> Result<Vec<KeyHeat>> {
    Ok(to_heat(&key_counts(conn, range)?))
}

/// 快捷键排行前 `n` 名（逻辑日 `[first, last]`）。
pub fn top_shortcuts(
    conn: &Connection,
    first: Date,
    last: Date,
    n: usize,
) -> Result<Vec<(String, i64)>> {
    let mut v = shortcut_counts(conn, first, last)?;
    v.truncate(n);
    Ok(v)
}

/// 区间内的鼠标合计。
pub fn mouse_summary(conn: &Connection, range: TimeRange) -> Result<MouseSummary> {
    Ok(MouseSummary::from_counts(&input_totals(conn, range)?))
}

/// 键盘统计页一次拿全（逻辑日 `[first, last]`）。
pub fn keyboard_summary(
    conn: &Connection,
    first: Date,
    last: Date,
    start: DayStart,
    tz: &dyn TimeZone,
) -> Result<KeyboardSummary> {
    let range = TimeRange::from(daytime::days_range(first, last, start, tz));
    let imported = crate::migration::keyboard(conn, first, last, start, tz)?;
    let mut totals = input_totals(conn, range)?;
    totals.add(&imported.input);
    let mut hourly = keys_by_local_hour(conn, range, tz)?;
    for (hour, n) in hourly.iter_mut().zip(imported.hours) {
        *hour += n;
    }
    let minute_keys = minute_keys(conn, range)?;
    let typing = typing_speed(&minute_keys);
    Ok(KeyboardSummary {
        range,
        total_keys: totals.keys,
        keys: to_heat(&imported.merged_keys(key_counts(conn, range)?)),
        shortcuts: imported.merged_shortcuts(shortcut_counts(conn, first, last)?),
        hourly,
        imported,
        mouse: MouseSummary::from_counts(&totals),
        minute_keys,
        typing,
    })
}

/// 虚拟键码在界面上的名字（报告「最常按的键」用）。未知键码返回 `None`。
pub fn vk_name(vk: u16) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const FKEYS: [&str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    Some(match vk {
        0x41..=0x5A => LETTERS[usize::from(vk - 0x41)],
        0x30..=0x39 => DIGITS[usize::from(vk - 0x30)],
        0x60..=0x69 => DIGITS[usize::from(vk - 0x60)],
        0x70..=0x7B => FKEYS[usize::from(vk - 0x70)],
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x10 | 0xA0 | 0xA1 => "Shift",
        0x11 | 0xA2 | 0xA3 => "Ctrl",
        0x12 | 0xA4 | 0xA5 => "Alt",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "空格",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "←",
        0x26 => "↑",
        0x27 => "→",
        0x28 => "↓",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B | 0x5C => "Win",
        0x5D => "Menu",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => return None,
    })
}
