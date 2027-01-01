//! 浏览器网站计时统计：按浏览器 exe 名查区间内各域名的使用秒数、子页面与专注会话。

use rusqlite::Connection;

use crate::db::Result;
use crate::model::TimeRange;

/// 某个域名在区间内的累计秒数与访问次数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDomain {
    pub domain: String,
    pub secs: i64,
    pub visits: i64,
}

/// 某个子页面在区间内的累计秒数与访问次数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    pub domain: String,
    pub page: String,
    pub secs: i64,
    pub visits: i64,
}

/// 专注会话汇总。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FocusSummary {
    pub sessions: i64,
    pub secs: i64,
    pub completed: i64,
}

/// 指定浏览器（exe 名，大小写不敏感）在区间内按域名汇总的时长（秒）与访问次数，按时长降序取前 `limit` 条。
pub fn web_domains(
    conn: &Connection,
    exe: &str,
    range: TimeRange,
    limit: usize,
) -> Result<Vec<WebDomain>> {
    let mut stmt = conn.prepare_cached(
        "SELECT domain, SUM(secs) AS total, SUM(visits) AS visits FROM web_minute
         WHERE exe = ?1 AND minute_ts >= ?2 AND minute_ts < ?3
         GROUP BY domain HAVING total > 0 OR visits > 0
         ORDER BY total DESC, visits DESC, domain LIMIT ?4",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![exe, range.start, range.end, limit as i64],
        |r| {
            Ok(WebDomain {
                domain: r.get(0)?,
                secs: r.get(1)?,
                visits: r.get(2)?,
            })
        },
    )?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

/// 所有浏览器合计：区间内按域名汇总（限额提醒、弹窗排行用）。
pub fn web_domains_all(conn: &Connection, range: TimeRange, limit: usize) -> Result<Vec<WebDomain>> {
    let mut stmt = conn.prepare_cached(
        "SELECT domain, SUM(secs) AS total, SUM(visits) AS visits FROM web_minute
         WHERE minute_ts >= ?1 AND minute_ts < ?2
         GROUP BY domain HAVING total > 0 OR visits > 0
         ORDER BY total DESC, visits DESC, domain LIMIT ?3",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![range.start, range.end, limit as i64],
        |r| {
            Ok(WebDomain {
                domain: r.get(0)?,
                secs: r.get(1)?,
                visits: r.get(2)?,
            })
        },
    )?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

/// 指定浏览器在区间内按子页面汇总的时长与访问次数。
pub fn web_pages(
    conn: &Connection,
    exe: &str,
    range: TimeRange,
    limit: usize,
) -> Result<Vec<WebPage>> {
    let mut stmt = conn.prepare_cached(
        "SELECT domain, page, SUM(secs) AS total, SUM(visits) AS visits FROM web_page_minute
         WHERE exe = ?1 AND minute_ts >= ?2 AND minute_ts < ?3
         GROUP BY domain, page HAVING total > 0 OR visits > 0
         ORDER BY total DESC, visits DESC, domain, page LIMIT ?4",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![exe, range.start, range.end, limit as i64],
        |r| {
            Ok(WebPage {
                domain: r.get(0)?,
                page: r.get(1)?,
                secs: r.get(2)?,
                visits: r.get(3)?,
            })
        },
    )?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

/// 区间内开始的专注会话汇总（`start_ts` 落在 `[from, to)`）。
pub fn focus_summary(conn: &Connection, from: i64, to: i64) -> Result<FocusSummary> {
    let mut stmt = conn.prepare_cached(
        "SELECT COUNT(*), COALESCE(SUM(actual_secs), 0), COALESCE(SUM(completed), 0)
         FROM focus_session WHERE start_ts >= ?1 AND start_ts < ?2",
    )?;
    stmt.query_row(rusqlite::params![from, to], |r| {
        Ok(FocusSummary {
            sessions: r.get(0)?,
            secs: r.get(1)?,
            completed: r.get(2)?,
        })
    })
    .map_err(Into::into)
}
