//! 浏览器网站统计的规则引擎：域名归一化、白名单、子页面匹配、网站分类。
//!
//! 规则都写在 `config.toml` 的 `[web]` 里，格式面向人直接填写：
//! - 白名单：`example.com` 或 `example.com/private`（整站或某个路径前缀跳过统计）
//! - 子页面：`bilibili.com/video/`、`youtube.com/watch`（命中的页面单独统计时长和访问次数）
//! - 分类：`视频: bilibili.com, youtube.com`（一行一个类目，未命中的用内置分类）

/// 规整扩展上报的 hostname：小写、去掉 `www.`、归并到可注册域名（`news.bilibili.com` → `bilibili.com`）。
/// 非法内容返回空串。
pub fn normalize_host(host: &str) -> String {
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
    if host == "localhost"
        || !host.contains('.')
        || host
            .split('.')
            .all(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        return host.to_string();
    }
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if labels.len() <= 2 {
        return labels.join(".");
    }
    // 二级后缀归并：com.cn / co.uk / co.jp / com.au …
    const SECOND: &[&str] = &[
        "com", "net", "org", "gov", "edu", "ac", "co", "or", "ne", "go", "mil",
    ];
    let n = labels.len();
    let take = if SECOND.contains(&labels[n - 2]) && labels[n - 1].len() == 2 {
        3
    } else {
        2
    };
    labels[n - take..].join(".")
}

/// 扩展上报的页面令牌：`host|encodeURIComponent(pathname + search)`（旧版只发 host）。
/// 返回 `(host, 解码后的 path+search)`。
pub fn split_token(token: &str) -> (String, String) {
    match token.split_once('|') {
        Some((host, path)) => (host.to_string(), decode_percent(path)),
        None => (token.to_string(), String::new()),
    }
}

/// 轻量 percent-decode（只解 `%XX`，不把 `+` 当空格）。
pub fn decode_percent(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Rule {
    domain: String,
    path: Option<String>,
}

fn parse_rule(line: &str) -> Option<Rule> {
    let mut s = line.trim();
    if s.is_empty() || s.starts_with('#') {
        return None;
    }
    for scheme in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(scheme) {
            s = rest;
            break;
        }
    }
    let s = s.strip_prefix("*.").unwrap_or(s);
    let (host, path) = match s.find(['/', '?']) {
        Some(i) if s.as_bytes()[i] == b'/' => (&s[..i], Some(s[i..].to_string())),
        Some(i) => (&s[..i], Some(format!("/{}", &s[i..]))),
        None => (s, None),
    };
    let domain = normalize_host(host);
    if domain.is_empty() {
        return None;
    }
    let path = path.and_then(|p| {
        let p = p.trim().trim_end_matches('/').to_string();
        (!p.is_empty()).then_some(p)
    });
    Some(Rule { domain, path })
}

fn domain_matches(rule_domain: &str, domain: &str) -> bool {
    domain == rule_domain || domain.ends_with(&format!(".{rule_domain}"))
}

/// 路径前缀是否命中：除字面前缀外，余下部分必须是空、`/` 或 `?`，
/// 避免 `example.com/private` 误伤 `/privateer`、`/watch` 误伤 `/watchlater`。
fn path_matches(path: &str, rule_path: &str) -> bool {
    path == rule_path
        || path
            .strip_prefix(rule_path)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
}

/// 是否命中白名单（整站或路径前缀）。
pub fn is_whitelisted(rules: &[String], domain: &str, path: &str) -> bool {
    let domain = normalize_host(domain);
    if domain.is_empty() {
        return false;
    }
    rules.iter().filter_map(|l| parse_rule(l)).any(|r| {
        domain_matches(&r.domain, &domain)
            && match &r.path {
                None => true,
                Some(p) => path_matches(path, p),
            }
    })
}

/// 子页面规则是否命中；命中时返回要单独统计的页面键（path + 查询，最长 200 字符）。
pub fn match_subpage(rules: &[String], domain: &str, path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let domain = normalize_host(domain);
    if domain.is_empty() {
        return None;
    }
    let hit = rules.iter().filter_map(|l| parse_rule(l)).any(|r| {
        let Some(rule_path) = &r.path else {
            return false;
        };
        domain_matches(&r.domain, &domain) && path_matches(path, rule_path)
    });
    if !hit {
        return None;
    }
    let page = path.split('#').next().unwrap_or(path);
    let mut end = page.len().min(200);
    while !page.is_char_boundary(end) {
        end -= 1;
    }
    Some(page[..end].to_string())
}

/// 按白名单/分类规则解析自定义类目行：`类目: 域名1, 域名2`。
pub fn parse_categories(lines: &[String]) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, rest)) = line.split_once('：').or_else(|| line.split_once(':')) else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let domains: Vec<String> = rest
            .split([',', '，', ';', '；', ' ', '\t'])
            .filter_map(|part| {
                let part = part.trim();
                if part.is_empty() {
                    return None;
                }
                let host = part.split(['/', '?']).next().unwrap_or(part);
                let host = host.strip_prefix("*.").unwrap_or(host);
                let d = normalize_host(host);
                (!d.is_empty()).then_some(d)
            })
            .collect();
        if !domains.is_empty() {
            out.push((name.to_string(), domains));
        }
    }
    out
}

/// 内置分类表：常见网站直接归好类，用户的自定义规则优先。
pub fn builtin_category(domain: &str) -> &'static str {
    let domain = normalize_host(domain);
    const TABLE: &[(&str, &[&str])] = &[
        (
            "视频",
            &[
                "bilibili.com",
                "youtube.com",
                "youtu.be",
                "iqiyi.com",
                "youku.com",
                "mgtv.com",
                "douyu.com",
                "huya.com",
                "douyin.com",
                "tiktok.com",
                "netflix.com",
                "twitch.tv",
                "acfun.cn",
                "xigua.com",
                "kuaishou.com",
            ],
        ),
        (
            "社交",
            &[
                "weibo.com",
                "zhihu.com",
                "xiaohongshu.com",
                "douban.com",
                "twitter.com",
                "x.com",
                "facebook.com",
                "instagram.com",
                "reddit.com",
                "discord.com",
                "telegram.org",
                "wechat.com",
                "tieba.com",
            ],
        ),
        (
            "开发",
            &[
                "github.com",
                "gitlab.com",
                "gitee.com",
                "stackoverflow.com",
                "csdn.net",
                "juejin.cn",
                "npmjs.com",
                "crates.io",
                "docs.rs",
                "rust-lang.org",
                "mozilla.org",
                "pypi.org",
                "huggingface.co",
                "vercel.com",
                "cloudflare.com",
            ],
        ),
        (
            "学习",
            &[
                "wikipedia.org",
                "coursera.org",
                "edx.org",
                "khanacademy.org",
                "cnki.net",
                "notion.so",
                "notion.site",
                "yuque.com",
                "quizlet.com",
                "duolingo.com",
                "codecademy.com",
            ],
        ),
        (
            "购物",
            &[
                "taobao.com",
                "tmall.com",
                "jd.com",
                "pinduoduo.com",
                "amazon.com",
                "ebay.com",
                "goofish.com",
                "dewu.com",
                "vip.com",
                "suning.com",
            ],
        ),
        (
            "新闻资讯",
            &[
                "thepaper.cn",
                "ifeng.com",
                "sina.com.cn",
                "163.com",
                "toutiao.com",
                "36kr.com",
                "huxiu.com",
            ],
        ),
        (
            "工具",
            &[
                "baidu.com",
                "google.com",
                "bing.com",
                "sogou.com",
                "so.com",
                "amap.com",
                "12306.cn",
                "alipay.com",
                "wps.cn",
                "office.com",
                "canva.com",
                "figma.com",
                "processon.com",
            ],
        ),
        (
            "游戏",
            &[
                "steampowered.com",
                "steamcommunity.com",
                "epicgames.com",
                "miyoushe.com",
                "4399.com",
                "taptap.cn",
            ],
        ),
    ];
    for (name, domains) in TABLE {
        if domains.iter().any(|d| domain_matches(d, &domain)) {
            return name;
        }
    }
    "其他"
}

/// 先看自定义分类，再回落到内置分类。
pub fn category_of(custom_lines: &[String], domain: &str) -> String {
    let domain = normalize_host(domain);
    if domain.is_empty() {
        return "其他".into();
    }
    for (name, domains) in parse_categories(custom_lines) {
        if domains.iter().any(|d| domain_matches(d, &domain)) {
            return name;
        }
    }
    builtin_category(&domain).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_hosts() {
        assert_eq!(normalize_host("www.Bilibili.com"), "bilibili.com");
        assert_eq!(normalize_host("live.bilibili.com"), "bilibili.com");
        assert_eq!(normalize_host("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(normalize_host("docs.google.com"), "google.com");
        assert_eq!(normalize_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(normalize_host(""), "");
        assert_eq!(normalize_host("bad host"), "");
    }

    #[test]
    fn tokens_roundtrip_encoded_path() {
        let (host, path) = split_token("bilibili.com|%2Fvideo%2FBV1%3Fp%3D2");
        assert_eq!(host, "bilibili.com");
        assert_eq!(path, "/video/BV1?p=2");
        let (host, path) = split_token("zhihu.com");
        assert_eq!(host, "zhihu.com");
        assert_eq!(path, "");
    }

    #[test]
    fn whitelist_matches_domain_and_path() {
        let rules = vec![
            "example.com".to_string(),
            "bilibili.com/private".to_string(),
        ];
        assert!(is_whitelisted(&rules, "example.com", "/anything"));
        assert!(is_whitelisted(&rules, "bilibili.com", "/private/x"));
        assert!(is_whitelisted(&rules, "bilibili.com", "/private?tab=1"));
        assert!(!is_whitelisted(&rules, "bilibili.com", "/privateer"));
        assert!(!is_whitelisted(&rules, "bilibili.com", "/video/1"));
        assert!(is_whitelisted(
            &["https://*.example.com".into()],
            "example.com",
            "/"
        ));
        assert!(is_whitelisted(
            &["https://*.example.com".into()],
            "www.example.com",
            "/"
        ));
    }

    #[test]
    fn subpage_rules_match_prefix() {
        let rules = vec![
            "bilibili.com/video/".to_string(),
            "youtube.com/watch".to_string(),
        ];
        assert_eq!(
            match_subpage(&rules, "bilibili.com", "/video/BV123?p=2").as_deref(),
            Some("/video/BV123?p=2")
        );
        assert_eq!(
            match_subpage(&rules, "youtube.com", "/watch?v=abc").as_deref(),
            Some("/watch?v=abc")
        );
        assert_eq!(match_subpage(&rules, "bilibili.com", "/"), None);
        assert_eq!(match_subpage(&rules, "youtube.com", "/watchlater"), None);
        assert_eq!(match_subpage(&rules, "bilibili.com", "/videos"), None);
    }

    #[test]
    fn categories_prefer_custom_then_builtin() {
        let custom = vec!["摸鱼: bilibili.com, zhihu.com".to_string()];
        assert_eq!(category_of(&custom, "bilibili.com"), "摸鱼");
        assert_eq!(
            category_of(&["自留: *.bilibili.com".into()], "live.bilibili.com"),
            "自留"
        );
        assert_eq!(category_of(&[], "bilibili.com"), "视频");
        assert_eq!(category_of(&[], "github.com"), "开发");
        assert_eq!(category_of(&[], "unknown-site.example"), "其他");
    }
}
