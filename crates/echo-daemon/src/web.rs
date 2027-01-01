//! 浏览器网站计时：扩展每 10 秒上报一次「当前聚焦标签页 + 所有正在出声的标签页」的页面令牌
//! （`host|encodeURIComponent(pathname + search)`）。相邻两次心跳之间的时间记到集合里每个域名头上；
//! 命中的子页面（`[web].subpages`）另记一份页面时长与访问次数；命中白名单的站点/路径直接跳过。
//! 超过 [`MAX_GAP`] 的空档（浏览器关闭、休眠）不计，新一次心跳视为新的浏览会话。

use std::collections::{HashMap, HashSet};

use echo_core::Db;
use echo_core::config::Web;
use echo_core::web_rules::{match_subpage, normalize_host, split_token};

/// 两次心跳间隔超过这么多秒就认为上报中断，不再累计。
const MAX_GAP: i64 = 15;

#[derive(Default)]
pub struct WebTracker {
    exe: String,
    /// 域名 -> 上一次心跳时间
    cur: HashMap<String, i64>,
    /// 域名 -> 本次连续浏览会话的起点
    domain_start: HashMap<String, i64>,
    /// (域名, 子页面) -> 上一次心跳时间
    pages: HashMap<(String, String), i64>,
}

impl WebTracker {
    /// 收到扩展上报的页面令牌集合。空集合表示浏览器失焦或当前不是网页。
    pub fn on_report(&mut self, db: &Db, exe: &str, tokens: &[String], now: i64, web: &Web) {
        let mut domains: Vec<String> = Vec::new();
        let mut pages: HashSet<(String, String)> = HashSet::new();
        for token in tokens {
            let (host, path) = split_token(token);
            let domain = normalize_host(&host);
            if domain.is_empty() || web.is_whitelisted(&domain, &path) {
                continue;
            }
            if !domains.contains(&domain) {
                domains.push(domain.clone());
            }
            if let Some(page) = match_subpage(&web.subpages, &domain, &path) {
                pages.insert((domain, page));
            }
        }
        if domains.is_empty() {
            self.close_all(db, now);
            return;
        }
        if !self.exe.is_empty() && !self.exe.eq_ignore_ascii_case(exe) {
            self.close_all(db, now);
        }
        let exe = exe.to_string();
        let exe = exe.as_str();
        self.exe = exe.to_string();

        // 心跳里没再出现的域名：上一刻已经切走，按当前时间结算并移除
        let gone: Vec<String> = self
            .cur
            .keys()
            .filter(|d| !domains.contains(d))
            .cloned()
            .collect();
        for d in gone {
            if let Some(last) = self.cur.remove(&d) {
                if let Some((start, secs)) = settle(last, now) {
                    credit_domain(db, start, exe, &d, secs);
                }
            }
            self.domain_start.remove(&d);
        }
        // 还在集合里的域名：把上次心跳到现在的时间记上；中断超过 MAX_GAP 视为新会话
        for d in &domains {
            if let Some(last) = self.cur.get(d).copied() {
                if now - last > MAX_GAP {
                    credit_domain(db, last, exe, d, MAX_GAP);
                    self.cur.insert(d.clone(), now);
                    self.domain_start.insert(d.clone(), now);
                } else if let Some((start, secs)) = settle(last, now) {
                    credit_domain(db, start, exe, d, secs);
                    self.cur.insert(d.clone(), now);
                }
            } else {
                self.cur.insert(d.clone(), now);
                self.domain_start.insert(d.clone(), now);
            }
        }

        // 子页面：消失的结算并移除
        let gone_pages: Vec<(String, String)> = self
            .pages
            .keys()
            .filter(|k| !pages.contains(*k))
            .cloned()
            .collect();
        for (domain, page) in gone_pages {
            if let Some(last) = self.pages.remove(&(domain.clone(), page.clone())) {
                if let Some((start, secs)) = settle(last, now) {
                    credit_page(db, start, exe, &domain, &page, secs);
                }
            }
        }
        for (domain, page) in pages {
            let key = (domain.clone(), page.clone());
            match self.pages.get(&key).copied() {
                Some(last) if now - last > MAX_GAP => {
                    credit_page(db, last, exe, &domain, &page, MAX_GAP);
                    self.pages.insert(key, now);
                    count_page_visit(db, now, exe, &domain, &page);
                }
                Some(last) => {
                    if let Some((start, secs)) = settle(last, now) {
                        credit_page(db, start, exe, &domain, &page, secs);
                        self.pages.insert(key, now);
                    }
                }
                None => {
                    self.pages.insert(key, now);
                    count_page_visit(db, now, exe, &domain, &page);
                }
            }
        }
    }

    /// 前台切换或暂停时结算当前所有域名并停止累计。
    pub fn stop(&mut self, db: &Db, now: i64) {
        self.close_all(db, now);
    }

    /// 定时检查：长时间没收到心跳的域名/页面按上限结算并丢弃。
    pub fn tick(&mut self, db: &Db, now: i64) {
        let exe = self.exe.clone();
        let expired: Vec<String> = self
            .cur
            .iter()
            .filter(|(_, last)| now - **last > MAX_GAP)
            .map(|(d, _)| d.clone())
            .collect();
        for d in expired {
            if let Some(last) = self.cur.remove(&d) {
                credit_domain(db, last, &exe, &d, MAX_GAP);
            }
            self.domain_start.remove(&d);
        }
        let expired_pages: Vec<(String, String)> = self
            .pages
            .keys()
            .filter(|k| now - *self.pages.get(*k).unwrap_or(&now) > MAX_GAP)
            .cloned()
            .collect();
        for key in expired_pages {
            if let Some(last) = self.pages.remove(&key) {
                credit_page(db, last, &exe, &key.0, &key.1, MAX_GAP);
            }
        }
        if self.cur.is_empty() {
            self.exe.clear();
        }
    }

    /// 当前连续浏览会话：(域名, 会话起点, 已持续秒数)。
    pub fn sessions(&self, now: i64) -> Vec<(String, i64, i64)> {
        let mut out: Vec<(String, i64, i64)> = self
            .cur
            .iter()
            .filter(|(_, last)| now - **last <= MAX_GAP)
            .map(|(d, last)| {
                let start = self.domain_start.get(d).copied().unwrap_or(*last);
                (d.clone(), start, (now - start).max(0))
            })
            .collect();
        out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// 直接丢掉当前状态，不入账（离开、暂停、数据重置时）。
    pub fn reset(&mut self) {
        self.cur.clear();
        self.domain_start.clear();
        self.pages.clear();
        self.exe.clear();
    }

    fn close_all(&mut self, db: &Db, end: i64) {
        let exe = std::mem::take(&mut self.exe);
        for (domain, last) in self.cur.drain() {
            if let Some((start, secs)) = settle(last, end) {
                credit_domain(db, start, &exe, &domain, secs);
            }
        }
        self.domain_start.clear();
        for ((domain, page), last) in self.pages.drain() {
            if let Some((start, secs)) = settle(last, end) {
                credit_page(db, start, &exe, &domain, &page, secs);
            }
        }
    }
}

/// 结算一次心跳间隔：返回（分钟归属的起始时间, 计入秒数）；中断超过 MAX_GAP 只补到上限。
fn settle(last: i64, now: i64) -> Option<(i64, i64)> {
    let gap = now - last;
    if gap <= 0 {
        return None;
    }
    Some((last, gap.min(MAX_GAP)))
}

fn credit_domain(db: &Db, start_ts: i64, exe: &str, domain: &str, secs: i64) {
    let minute = start_ts - start_ts.rem_euclid(60);
    if let Err(e) = db.add_web_secs(minute, exe, domain, secs) {
        echo_core::log_warn!("写入网站时长失败：{e}");
    }
}

fn credit_page(db: &Db, start_ts: i64, exe: &str, domain: &str, page: &str, secs: i64) {
    let minute = start_ts - start_ts.rem_euclid(60);
    if let Err(e) = db.add_web_page(minute, exe, domain, page, secs, 0) {
        echo_core::log_warn!("写入子页面时长失败：{e}");
    }
}

fn count_page_visit(db: &Db, now: i64, exe: &str, domain: &str, page: &str) {
    let minute = now - now.rem_euclid(60);
    if let Err(e) = db.add_web_page(minute, exe, domain, page, 0, 1) {
        echo_core::log_warn!("写入子页面访问次数失败：{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::{WebTracker, normalize_host};
    use echo_core::config::Web;
    use echo_core::model::TimeRange;
    use echo_core::{Db, stats};

    fn tok(s: &str) -> String {
        s.to_string()
    }

    #[test]
    fn normalizes_hosts() {
        assert_eq!(normalize_host("www.Bilibili.com"), "bilibili.com");
        assert_eq!(normalize_host("live.bilibili.com"), "bilibili.com");
        assert_eq!(normalize_host("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(normalize_host("docs.google.com"), "google.com");
        assert_eq!(normalize_host("www.gov.cn"), "gov.cn");
        assert_eq!(normalize_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(normalize_host("localhost"), "localhost");
        assert_eq!(normalize_host(""), "");
        assert_eq!(normalize_host("bad host"), "");
    }

    #[test]
    fn tracks_active_and_audible_domains_together() {
        let db = Db::open_in_memory().unwrap();
        let web = Web::default();
        let mut t = WebTracker::default();
        let both = vec![tok("www.bilibili.com"), tok("www.zhihu.com")];
        t.on_report(&db, "msedge.exe", &both, 100, &web);
        // 两次心跳之间两个域名都各记 10 秒
        t.on_report(&db, "msedge.exe", &both, 110, &web);
        // 有声标签停了：只剩 bilibili，zhihu 在 110 结算
        t.on_report(&db, "msedge.exe", &[tok("bilibili.com")], 120, &web);
        // 浏览器失焦：bilibili 在 125 结算
        t.on_report(&db, "msedge.exe", &[], 125, &web);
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

    #[test]
    fn whitelist_skips_and_subpages_are_counted_separately() {
        let db = Db::open_in_memory().unwrap();
        let web = Web {
            whitelist: vec!["secret.example".into(), "bilibili.com/private".into()],
            subpages: vec!["bilibili.com/video/".into()],
            ..Web::default()
        };
        let mut t = WebTracker::default();
        let tokens = vec![
            tok("secret.example|%2F"),
            tok("www.bilibili.com|%2Fvideo%2FBV1"),
        ];
        t.on_report(&db, "chrome.exe", &tokens, 100, &web);
        t.on_report(&db, "chrome.exe", &tokens, 110, &web);
        let tabs = vec![tok("www.bilibili.com|%2Fprivate%2Fmsg")];
        t.on_report(&db, "chrome.exe", &tabs, 120, &web);
        t.on_report(&db, "chrome.exe", &[], 130, &web);
        let range = TimeRange { start: 0, end: 500 };
        let domains = stats::web_domains(db.conn(), "chrome.exe", range, 10).unwrap();
        assert_eq!(domains.len(), 1);
        assert_eq!(domains[0].domain, "bilibili.com");
        assert_eq!(domains[0].secs, 20);
        let pages = stats::web_pages(db.conn(), "chrome.exe", range, 10).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].page, "/video/BV1");
        assert_eq!(pages[0].secs, 20);
        assert_eq!(pages[0].visits, 1);
    }

    #[test]
    fn sessions_restart_after_switch_away() {
        let db = Db::open_in_memory().unwrap();
        let web = Web::default();
        let mut t = WebTracker::default();
        let one = vec![tok("bilibili.com|%2Fvideo%2F1")];
        t.on_report(&db, "chrome.exe", &one, 100, &web);
        let s = t.sessions(110);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1, 100);
        assert_eq!(s[0].2, 10);
        t.on_report(&db, "chrome.exe", &[], 140, &web);
        assert!(t.sessions(150).is_empty());
        t.on_report(&db, "chrome.exe", &one, 200, &web);
        assert_eq!(t.sessions(210)[0].1, 200);
    }
}
