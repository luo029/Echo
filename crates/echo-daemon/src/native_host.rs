//! Chrome / Edge 扩展的 Native Messaging 宿主模式。
//!
//! 浏览器用 `chrome-extension://<id>/` 作为第一个参数启动 `EchoDaemon.exe` 时进入这里：
//! stdin/stdout 是 4 字节小端长度前缀 + UTF-8 JSON 的帧，把扩展上报的域名转发给正在运行的 daemon。
//! 只看 `{"domain":"..."}` 这一个字段，不依赖 serde。

use std::io::{self, Read};
use std::time::Duration;

use echo_core::ipc::Request;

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
        let raw = text
            .split_once("\"domain\":\"")
            .and_then(|(_, rest)| rest.split('"').next())
            .unwrap_or("");
        if raw.len() > 255 {
            continue;
        }
        let _ = crate::client::request(
            &Request::WebDomain {
                domain: raw.to_string(),
            },
            Duration::from_millis(800),
        );
    }
}
