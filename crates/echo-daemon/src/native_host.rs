//! Chrome / Edge 扩展的 Native Messaging 宿主模式。
//!
//! 浏览器用 `chrome-extension://<id>/` 作为第一个参数启动 `EchoDaemon.exe` 时进入这里：
//! stdin/stdout 是 4 字节小端长度前缀 + UTF-8 JSON 的帧，把扩展上报的域名转发给正在运行的 daemon。
//! 支持三种消息：`{"domains":["a","b"]}`（当前计时集合）、`{"domain":"..."}`（旧版扩展）、
//! `{"visit":"..."}`（访问次数）。不依赖 serde，手工提取字段。

use std::io::{self, Read};
use std::time::Duration;

use echo_core::ipc::Request;

fn request(text: &str) -> Option<Request> {
    if let Some((_, rest)) = text.split_once("\"visit\":\"") {
        let raw = rest.split('"').next().unwrap_or("");
        if raw.len() <= 255 {
            return Some(Request::WebVisit {
                domain: raw.to_string(),
            });
        }
        return None;
    }
    if let Some((_, rest)) = text.split_once("\"domains\":[") {
        let inside = rest.split(']').next().unwrap_or("");
        let domains: Vec<String> = inside
            .split(',')
            .filter_map(|part| {
                let raw = part.trim().trim_matches('"');
                (!raw.is_empty() && raw.len() <= 255).then(|| raw.to_string())
            })
            .collect();
        return Some(Request::WebDomains { domains });
    }
    let raw = text
        .split_once("\"domain\":\"")
        .and_then(|(_, rest)| rest.split('"').next())
        .unwrap_or("");
    (raw.len() <= 255).then(|| Request::WebDomain {
        domain: raw.to_string(),
    })
}

pub fn run() -> i32 {
    let mut stdin = io::stdin().lock();
    let mut len_buf = [0u8; 4];
    loop {
        if stdin.read_exact(&mut len_buf).is_err() {
            return 0;
        }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > 1024 * 1024 {
            return 0;
        }
        let mut buf = vec![0u8; len];
        if stdin.read_exact(&mut buf).is_err() {
            return 0;
        }
        let text = String::from_utf8_lossy(&buf);
        let Some(req) = request(&text) else {
            continue;
        };
        let _ = crate::client::request(&req, Duration::from_millis(800));
    }
}

#[cfg(test)]
mod tests {
    use super::request;
    use echo_core::ipc::Request;

    #[test]
    fn parses_domains_visit_and_legacy_domain() {
        assert_eq!(
            request(r#"{"domains":["a.com","b.com"]}"#),
            Some(Request::WebDomains {
                domains: vec!["a.com".into(), "b.com".into()]
            })
        );
        assert_eq!(
            request(r#"{"domains":[]}"#),
            Some(Request::WebDomains { domains: vec![] })
        );
        assert_eq!(
            request(r#"{"visit":"www.bilibili.com"}"#),
            Some(Request::WebVisit {
                domain: "www.bilibili.com".into()
            })
        );
        assert_eq!(
            request(r#"{"domain":"zhihu.com"}"#),
            Some(Request::WebDomain {
                domain: "zhihu.com".into()
            })
        );
        assert_eq!(request(r#"{"domain":""}"#), Some(Request::WebDomain { domain: "".into() }));
    }
}
