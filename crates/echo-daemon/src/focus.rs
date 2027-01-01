//! 番茄钟专注计时：`Idle → Focus → Break → Idle` 三态，由 daemon 每 5 秒推进一次。
//! 专注结束写入 `focus_session` 并弹 Toast；休息结束再提醒一次回到工作。

use echo_core::Db;
use echo_core::ipc::FocusState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Focus,
    Break,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Focus => "focus",
            Phase::Break => "break",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusEvent {
    pub focus_done: Option<u32>,
    pub break_done: bool,
}

#[derive(Debug, Default)]
pub struct FocusTimer {
    phase: Phase,
    started_at: i64,
    planned_secs: i64,
    break_secs: i64,
}

impl FocusTimer {
    /// 开始（或重新开始）一段专注。`minutes` 夹到 1..=240。
    pub fn start(&mut self, minutes: u32, break_minutes: u32, now: i64) {
        let minutes = minutes.clamp(1, 240);
        self.phase = Phase::Focus;
        self.started_at = now;
        self.planned_secs = i64::from(minutes) * 60;
        self.break_secs = i64::from(break_minutes.min(120)) * 60;
    }

    /// 手动结束：专注阶段记一条未完成的会话；休息阶段直接回到空闲。
    pub fn stop(&mut self, db: &Db, now: i64) {
        if self.phase == Phase::Focus {
            let actual = (now - self.started_at).clamp(0, self.planned_secs);
            if actual >= 60 {
                if let Err(e) = db.add_focus_session(
                    self.started_at,
                    now,
                    self.planned_secs,
                    actual,
                    false,
                ) {
                    echo_core::log_warn!("写入专注会话失败：{e}");
                }
            }
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.started_at = 0;
        self.planned_secs = 0;
    }

    /// 每 5 秒调用一次：到点自动切换阶段并返回要发的通知。
    pub fn tick(&mut self, db: &Db, now: i64) -> Option<FocusEvent> {
        match self.phase {
            Phase::Idle => None,
            Phase::Focus => {
                let elapsed = now - self.started_at;
                if elapsed < self.planned_secs {
                    return None;
                }
                let actual = elapsed.clamp(0, self.planned_secs);
                if let Err(e) = db.add_focus_session(
                    self.started_at,
                    now,
                    self.planned_secs,
                    actual,
                    true,
                ) {
                    echo_core::log_warn!("写入专注会话失败：{e}");
                }
                let minutes = (self.planned_secs / 60).max(1) as u32;
                if self.break_secs > 0 {
                    self.phase = Phase::Break;
                    self.started_at = now;
                    self.planned_secs = self.break_secs;
                } else {
                    self.reset();
                }
                Some(FocusEvent {
                    focus_done: Some(minutes),
                    break_done: false,
                })
            }
            Phase::Break => {
                if now - self.started_at >= self.planned_secs {
                    self.reset();
                    Some(FocusEvent {
                        focus_done: None,
                        break_done: true,
                    })
                } else {
                    None
                }
            }
        }
    }

    pub fn state(&self, now: i64) -> FocusState {
        match self.phase {
            Phase::Idle => FocusState {
                phase: "idle".into(),
                remaining_secs: 0,
                planned_secs: 0,
                started_at: None,
            },
            _ => FocusState {
                phase: self.phase.as_str().into(),
                remaining_secs: (self.started_at + self.planned_secs - now).max(0),
                planned_secs: self.planned_secs,
                started_at: Some(self.started_at),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_core::stats;

    #[test]
    fn focus_completes_records_session_and_enters_break() {
        let db = Db::open_in_memory().unwrap();
        let mut f = FocusTimer::default();
        f.start(25, 5, 1000);
        assert_eq!(f.state(1060).remaining_secs, 1440);
        assert!(f.tick(&db, 2490).is_none());
        let ev = f.tick(&db, 2500).unwrap();
        assert_eq!(ev.focus_done, Some(25));
        assert_eq!(f.state(2500).phase, "break");
        let sum = stats::focus_summary(db.conn(), 0, 3000).unwrap();
        assert_eq!(sum.sessions, 1);
        assert_eq!(sum.secs, 1500);
        assert_eq!(sum.completed, 1);
        // 休息结束
        let ev = f.tick(&db, 2800).unwrap();
        assert!(ev.break_done);
        assert_eq!(f.state(2800).phase, "idle");
    }

    #[test]
    fn manual_stop_records_incomplete_session() {
        let db = Db::open_in_memory().unwrap();
        let mut f = FocusTimer::default();
        f.start(25, 5, 1000);
        f.stop(&db, 1610);
        assert_eq!(f.state(1610).phase, "idle");
        let sum = stats::focus_summary(db.conn(), 0, 3000).unwrap();
        assert_eq!(sum.sessions, 1);
        assert_eq!(sum.completed, 0);
        assert_eq!(sum.secs, 610);
    }
}
