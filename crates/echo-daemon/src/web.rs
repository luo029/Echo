//! 浏览器网站计时：扩展每 10 秒上报一次当前聚焦标签页的域名（失焦或没有网页时发空串）。
//! 相邻两次心跳之间的时间记到当前域名头上；超过 [`MAX_GAP`] 的空档（浏览器关闭、休眠）不计。

use echo_core::Db;

/// 两次心跳间隔超过这么多秒就认为上报中断，不再累计。
const MAX_GAP: i64 = 15;

#[derive(Default)]
pub struct WebTracker {
    cur: Option<Cur>,
}

struct Cur {
    exe: String,
    domain: String,
    last_ts: i64,
}

impl WebTracker {
    /// 收到扩展上报。`domain` 为空表示浏览器失焦或当前不是网页。
    pub fn on_report(&mut self, db: &Db, exe: &str, domain: &str, now: i64) {
        let domain = normalize(domain);
        if let Some(c) = self.cur.as_mut()
            && !domain.is_empty()
            && c.exe == exe
            && c.domain == domain
        {
            let gap = (now - c.last_ts).clamp(0, MAX_GAP);
            if gap > 0 {
                credit(db, c.last_ts, &c.exe, &c.domain, gap);
                c.last_ts = now;
            }
            return;
        }
        self.close(db, now);
        if !domain.is_empty() {
            self.cur = Some(Cur {
                exe: exe.to_string(),
                domain,
                last_ts: now,
            });
        }
    }

    /// 前台切换或暂停时结算当前域名并停止累计。
    pub fn stop(&mut self, db: &Db, now: i64) {
        self.close(db, now);
    }

    /// 定时检查：长时间没收到心跳就按上限结算并丢弃。
    pub fn tick(&mut self, db: &Db, now: i64) {
        if let Some(c) = &self.cur
            && now - c.last_ts > MAX_GAP
        {
            let end = c.last_ts + MAX_GAP;
            self.close(db, end);
        }
    }

    /// 直接丢掉当前状态，不入账（离开、暂停、数据重置时）。
    pub fn reset(&mut self) {
        self.cur = None;
    }

    fn close(&mut self, db: &Db, end: i64) {
        if let Some(c) = self.cur.take() {
            let gap = (end - c.last_ts).clamp(0, MAX_GAP);
            if gap > 0 {
                credit(db, c.last_ts, &c.exe, &c.domain, gap);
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
    use super::normalize;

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
}
