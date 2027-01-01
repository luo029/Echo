//! 浏览器网站计时：扩展每 10 秒上报一次「当前聚焦标签页 + 所有正在出声的标签页」的域名集合
//! （失焦或没有网页时发空集合）。相邻两次心跳之间的时间记到集合里每个域名头上；
//! 超过 [`MAX_GAP`] 的空档（浏览器关闭、休眠）不计。

use std::collections::HashMap;

use echo_core::Db;

/// 两次心跳间隔超过这么多秒就认为上报中断，不再累计。
const MAX_GAP: i64 = 15;

#[derive(Default)]
pub struct WebTracker {
    exe: String,
    /// 域名 -> 上一次心跳时间
    cur: HashMap<String, i64>,
}

impl WebTracker {
    /// 收到扩展上报的域名集合。空集合表示浏览器失焦或当前不是网页。
    pub fn on_report(&mut self, db: &Db, exe: &str, domains: &[String], now: i64) {
        let mut next: Vec<String> = Vec::new();
        for d in domains {
            let d = normalize(d);
            if !d.is_empty() && !next.contains(&d) {
                next.push(d);
            }
        }
        if next.is_empty() {
            self.close_all(db, now);
            return;
        }
        if !self.exe.is_empty() && !self.exe.eq_ignore_ascii_case(exe) {
            self.close_all(db, now);
        }
        self.exe = exe.to_string();
        // 心跳里没再出现的域名：上一刻已经切走，按当前时间结算并移除
        let gone: Vec<String> = self
            .cur
            .keys()
            .filter(|d| !next.iter().any(|n| n == *d))
            .cloned()
            .collect();
        for d in gone {
            if let Some(last) = self.cur.remove(&d) {
                let gap = (now - last).clamp(0, MAX_GAP);
                if gap > 0 {
                    credit(db, last, exe, &d, gap);
                }
            }
        }
        // 还在集合里的域名：把上次心跳到现在的时间记上
        for d in &next {
            if let Some(last) = self.cur.get_mut(d) {
                let gap = (now - *last).clamp(0, MAX_GAP);
                if gap > 0 {
                    credit(db, *last, exe, d, gap);
                    *last = now;
                }
            } else {
                self.cur.insert(d.clone(), now);
            }
        }
    }

    /// 前台切换或暂停时结算当前所有域名并停止累计。
    pub fn stop(&mut self, db: &Db, now: i64) {
        self.close_all(db, now);
    }

    /// 定时检查：长时间没收到心跳的域名按上限结算并丢弃。
    pub fn tick(&mut self, db: &Db, now: i64) {
        let expired: Vec<String> = self
            .cur
            .iter()
            .filter(|(_, last)| now - **last > MAX_GAP)
            .map(|(d, _)| d.clone())
            .collect();
        let exe = self.exe.clone();
        for d in expired {
            if self.cur.remove(&d).is_some() {
                credit(db, now - MAX_GAP, &exe, &d, MAX_GAP);
            }
        }
        if self.cur.is_empty() {
            self.exe.clear();
        }
    }

    /// 直接丢掉当前状态，不入账（离开、暂停、数据重置时）。
    pub fn reset(&mut self) {
        self.cur.clear();
        self.exe.clear();
    }

    fn close_all(&mut self, db: &Db, end: i64) {
        let exe = std::mem::take(&mut self.exe);
        for (domain, last) in self.cur.drain() {
            let gap = (end - last).clamp(0, MAX_GAP);
            if gap > 0 {
                credit(db, last, &exe, &domain, gap);
            }
        }
    }
}

fn credit(db: &Db, start_ts: i64, exe: &str, domain: &str, secs: i64) {
    let minute = start_ts - start_ts.rem_euclid(60);
    if let Err(e) = db.add_web_secs(minute, exe, domain, secs) {
        echo_core::log_warn!("写入网站时长失败：{e}");
    }
}

/// 规整扩展上报的 hostname：小写、去掉 `www.`、归并到可注册域名（`news.bilibili.com` → `bilibili.com`）。
/// 非法内容返回空串。
pub fn normalize(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 200 {
        return String::new();
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return String::new();
    }
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host == "localhost" || !host.contains('.') || host.split('.').all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        return host.to_string();
    }
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if labels.len() <= 2 {
        return labels.join(".");
    }
    // 二级后缀归并：com.cn / co.uk / co.jp / com.au …
    const SECOND: &[&str] = &["com", "net", "org", "gov", "edu", "ac", "co", "or", "ne", "go", "mil"];
    let n = labels.len();
    let take = if SECOND.contains(&labels[n - 2]) && labels[n - 1].len() == 2 {
        3
    } else {
        2
    };
    labels[n - take..].join(".")
}

#[cfg(test)]
mod tests {
    use super::{WebTracker, normalize};
    use echo_core::model::TimeRange;
    use echo_core::{Db, stats};

    #[test]
    fn normalizes_hosts() {
        assert_eq!(normalize("www.Bilibili.com"), "bilibili.com");
        assert_eq!(normalize("live.bilibili.com"), "bilibili.com");
        assert_eq!(normalize("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(normalize("docs.google.com"), "google.com");
        assert_eq!(normalize("www.gov.cn"), "gov.cn");
        assert_eq!(normalize("127.0.0.1"), "127.0.0.1");
        assert_eq!(normalize("localhost"), "localhost");
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("bad host"), "");
    }

    #[test]
    fn tracks_active_and_audible_domains_together() {
        let db = Db::open_in_memory().unwrap();
        let mut t = WebTracker::default();
        let both = vec!["www.bilibili.com".to_string(), "www.zhihu.com".to_string()];
        t.on_report(&db, "msedge.exe", &both, 100);
        // 两次心跳之间两个域名都各记 10 秒
        t.on_report(&db, "msedge.exe", &both, 110);
        // 有声标签停了：只剩 bilibili，zhihu 在 110 结算
        t.on_report(&db, "msedge.exe", &["bilibili.com".to_string()], 120);
        // 浏览器失焦：bilibili 在 125 结算
        t.on_report(&db, "msedge.exe", &[], 125);
        let range = TimeRange { start: 0, end: 500 };
        let rows = stats::web_domains(db.conn(), "msedge.exe", range, 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].domain, "bilibili.com");
        assert_eq!(rows[0].secs, 25);
        assert_eq!(rows[1].domain, "zhihu.com");
        assert_eq!(rows[1].secs, 20);
    }

    #[test]
    fn visits_accumulate_alongside_secs() {
        let db = Db::open_in_memory().unwrap();
        db.add_web_secs(60, "msedge.exe", "bilibili.com", 10).unwrap();
        db.add_web_visit(60, "msedge.exe", "bilibili.com").unwrap();
        db.add_web_visit(60, "msedge.exe", "bilibili.com").unwrap();
        db.add_web_secs(60, "msedge.exe", "bilibili.com", 5).unwrap();
        let rows = stats::web_domains(
            db.conn(),
            "msedge.exe",
            TimeRange { start: 0, end: 120 },
            10,
        )
        .unwrap();
        assert_eq!(rows[0].secs, 15);
        assert_eq!(rows[0].visits, 2);
    }
}
