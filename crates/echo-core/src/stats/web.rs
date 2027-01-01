//! 浏览器网站计时统计：按浏览器 exe 名查区间内各域名的使用秒数。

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
