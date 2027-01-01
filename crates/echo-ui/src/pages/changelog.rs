//! 应用内「功能更新」数据：直接解析仓库根目录的 `CHANGELOG.md`。
//!
//! `CHANGELOG.md` 是功能更新的唯一数据源，GitHub 页面和安装后的 Echo 设置页
//! 看到的是同一份内容。约定格式：
//!
//! ```markdown
//! ## 2027-01-01 · 三项新功能
//! ### 新功能
//! - **标题**：说明文字
//! ```

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, ChangelogData, ChangelogEntry};

/// 编译时嵌入的 `CHANGELOG.md`。
pub const CONTENT: &str = include_str!("../../../../CHANGELOG.md");

/// 解析后的一条更新记录；同一条目里相邻记录共享标题和分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub heading: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub show_heading: bool,
    pub show_kind: bool,
}

/// 把 `CHANGELOG.md` 解析成弹窗可渲染的扁平条目列表。
pub fn parse(md: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut kind = String::new();
    let mut pending_heading = false;
    let mut pending_kind = false;

    for raw in md.lines() {
        let line = raw.trim();
        if let Some(h) = line.strip_prefix("## ") {
            heading = h.trim().to_owned();
            kind.clear();
            pending_heading = true;
            pending_kind = false;
        } else if let Some(k) = line.strip_prefix("### ") {
            kind = k.trim().to_owned();
            pending_kind = true;
        } else if let Some(item) = line.strip_prefix("- ") {
            if heading.is_empty() {
                continue;
            }
            let (title, detail) = split_item(item);
            let show_heading = std::mem::take(&mut pending_heading);
            let show_kind = std::mem::take(&mut pending_kind);
            out.push(Entry {
                heading: heading.clone(),
                kind: kind.clone(),
                title: title.to_owned(),
                detail: detail.to_owned(),
                show_heading,
                show_kind,
            });
        }
    }
    out
}

/// 把 `**标题**：说明` 拆成标题和说明；没有加粗标记时整行当标题。
fn split_item(item: &str) -> (&str, &str) {
    let item = item.trim();
    if let Some(rest) = item.strip_prefix("**")
        && let Some((title, after)) = rest.split_once("**")
    {
        let detail = after.trim_start_matches(['：', ':']).trim();
        return (title.trim(), detail);
    }
    (item, "")
}

/// 把嵌入的功能更新填入 `ChangelogData`。
pub fn setup(ui: &AppWindow) {
    let entries: Vec<ChangelogEntry> = parse(CONTENT)
        .into_iter()
        .map(|e| ChangelogEntry {
            heading: e.heading.into(),
            kind: e.kind.into(),
            title: e.title.into(),
            detail: e.detail.into(),
            show_heading: e.show_heading,
            show_kind: e.show_kind,
        })
        .collect();
    ui.global::<ChangelogData>()
        .set_entries(ModelRc::from(Rc::new(VecModel::from(entries))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_kinds_and_items() {
        let md = "# 功能更新\n\n## 2027-01-01 · 三项新功能\n\n### 新功能\n\n- **打字速度**：键盘页显示。\n- **网站统计**：详情页排行。\n\n### 修复\n\n- **旧图标**：清理缓存。\n";
        let entries = parse(md);
        assert_eq!(entries.len(), 3);
        assert!(entries[0].show_heading && entries[0].show_kind);
        assert_eq!(entries[0].heading, "2027-01-01 · 三项新功能");
        assert_eq!(entries[0].kind, "新功能");
        assert_eq!(entries[0].title, "打字速度");
        assert_eq!(entries[0].detail, "键盘页显示。");
        assert!(!entries[1].show_heading && !entries[1].show_kind);
        assert_eq!(entries[2].kind, "修复");
        assert!(entries[2].show_kind && !entries[2].show_heading);
    }
}
