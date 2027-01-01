//! Chrome / Edge 扩展的 Native Messaging 宿主模式。
//!
//! 浏览器用 `chrome-extension://<id>/` 作为第一个参数启动 `EchoDaemon.exe` 时进入这里：
//! stdin/stdout 是 4 字节小端长度前缀 + UTF-8 JSON 的帧。
//! 支持的消息：
//! - `{"tokens":["host|encodedPath",...]}`：新版扩展的计时集合（含 URL 路径）
//! - `{"domains":["a.com","b.com"]}`：旧版计时集合；`{"domain":"..."}`：更旧的单域名
//! - `{"visit":"host|encodedPath"}`：访问次数
//! - `{"popup":true,"domain":"..."}`：查询弹窗数据，回一帧 `Response::Popup`
//! - `{"focusStart":true,"minutes":25}` / `{"focusStop":true}`：番茄钟控制，回一帧 `Response::Focus`
//! 不依赖 serde，手工提取字段（令牌里的 `|` 和 `%` 不会与 JSON 标点冲突）。

use std::io::{self, Read, Write};
use std::time::Duration;

use echo_core::ipc::Request;

struct Action {
    req: Request,
    /// 需要把 daemon 的响应写回扩展
    reply: bool,
}

fn string_list(text: &str, key: &str) -> Option<Vec<String>> {
    let marker = format!("\"{key}\":[");
    let (_, rest) = text.split_once(&marker)?;
    let inside = rest.split(']').next().unwrap_or("");
    Some(
        inside
            .split(',')
            .filter_map(|part| {
                let raw = part.trim().trim_matches('"');
                (!raw.is_empty() && raw.len() <= 600).then(|| raw.to_string())
            })
            .collect(),
    )
}

fn string_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("\"{key}\":\"");
    text.split_once(&marker)
        .and_then(|(_, rest)| rest.split('"').next())
}

fn parse(text: &str) -> Option<Action> {
    if text.contains("\"popup\"") {
        let domain = string_field(text, "domain").unwrap_or("").to_string();
        if domain.len() > 255 {
            return None;
        }
        return Some(Action {
            req: Request::PopupState { domain },
            reply: true,
        });
    }
    if text.contains("\"focusStart\"") {
        let minutes = text
            .split_once("\"minutes\":")
            .and_then(|(_, rest)| rest.split([',', '}']).next())
            .and_then(|n| n.trim().parse::<u32>().ok());
        return Some(Action {
            req: Request::FocusStart { minutes },
            reply: true,
        });
    }
    if text.contains("\"focusStop\"") {
        return Some(Action {
            req: Request::FocusStop,
            reply: true,
        });
    }
    if let Some(tokens) = string_list(text, "tokens") {
        return Some(Action {
            req: Request::WebTokens { tokens },
            reply: false,
        });
    }
    if let Some((_, rest)) = text.split_once("\"visit\":\"") {
        let raw = rest.split('"').next().unwrap_or("");
        return (raw.len() <= 600).then(|| Action {
            req: Request::WebVisit {
                domain: raw.to_string(),
            },
            reply: false,
        });
    }
    if let Some(domains) = string_list(text, "domains") {
        return Some(Action {
            req: Request::WebDomains { domains },
            reply: false,
        });
    }
    let raw = string_field(text, "domain").unwrap_or("");
    (raw.len() <= 600).then(|| Action {
        req: Request::WebDomain {
            domain: raw.to_string(),
        },
        reply: false,
    })
}

pub fn run() -> i32 {
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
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
        let Some(action) = parse(&text) else {
            continue;
        };
        let resp = crate::client::request(&action.req, Duration::from_millis(800));
        if !action.reply {
            continue;
        }
        let line = match resp {
            Ok(r) => r.to_line(),
            Err(e) => echo_core::ipc::Response::Error {
                message: e.to_string(),
            }
            .to_line(),
        };
        let bytes = line.as_bytes();
        let n = (bytes.len() as u32).to_le_bytes();
        if stdout.write_all(&n).is_err() || stdout.write_all(bytes).is_err() || stdout.flush().is_err() {
            return 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use echo_core::ipc::Request;

    #[test]
    fn parses_tokens_visit_and_legacy_domain() {
        let a = parse(r#"{"tokens":["a.com|%2Fvideo%2F1","b.com|%2F"]}"#).unwrap();
        assert!(!a.reply);
        assert_eq!(
            a.req,
            Request::WebTokens {
                tokens: vec!["a.com|%2Fvideo%2F1".into(), "b.com|%2F".into()]
            }
        );
        let a = parse(r#"{"domains":[]}"#).unwrap();
        assert_eq!(a.req, Request::WebDomains { domains: vec![] });
        let a = parse(r#"{"visit":"www.bilibili.com|%2Fvideo%2F1"}"#).unwrap();
        assert_eq!(
            a.req,
            Request::WebVisit {
                domain: "www.bilibili.com|%2Fvideo%2F1".into()
            }
        );
        let a = parse(r#"{"domain":"zhihu.com"}"#).unwrap();
        assert_eq!(
            a.req,
            Request::WebDomain {
                domain: "zhihu.com".into()
            }
        );
    }

    #[test]
    fn parses_popup_and_focus_control() {
        let a = parse(r#"{"popup":true,"domain":"bilibili.com"}"#).unwrap();
        assert!(a.reply);
        assert_eq!(
            a.req,
            Request::PopupState {
                domain: "bilibili.com".into()
            }
        );
        let a = parse(r#"{"focusStart":true,"minutes":30}"#).unwrap();
        assert!(a.reply);
        assert_eq!(a.req, Request::FocusStart { minutes: Some(30) });
        let a = parse(r#"{"focusStart":true}"#).unwrap();
        assert_eq!(a.req, Request::FocusStart { minutes: None });
        let a = parse(r#"{"focusStop":true}"#).unwrap();
        assert_eq!(a.req, Request::FocusStop);
    }
}
