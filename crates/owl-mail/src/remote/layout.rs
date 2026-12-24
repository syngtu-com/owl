//! 原信的 HTML 和阅读区纯文本可能是两份 MIME 内容。只用图片前后的
//! 可见文字定位，不渲染 HTML，也不把 URL、锚点或正文副本写入数据库。
//! @author Andersen
use super::{Kind, Sources, Url};

/// 可见正文和图片位置的关联信息。
#[derive(Default)]
pub(super) struct Layout {
    /// 用于定位的可读文字。
    pub text: String,
    /// 图片在正文中的位置标记。
    pub marks: Vec<(Url, usize)>,
}

impl Sources {
    /// 从排版结构提取可见内容。
    pub(crate) fn visible_text(&mut self, s: &str) {
        self.layout
            .text
            .extend(s.chars().filter(|c| !c.is_whitespace()));
    }

    /// 返回阅读区正文中的 UTF-8 字节边界、来源和该来源内的下载序号。
    /// 仅在取得原信后计算一次。按最终分组查找，排除后来升级为追踪的地址。
    pub fn placements(&self, body: &str) -> Vec<(usize, String, usize)> {
        let mut result = Vec::new();
        if self.layout.marks.is_empty() {
            return result;
        }
        let mut plain = String::new();
        let mut offsets = Vec::new();
        for (i, c) in body.char_indices().take(512 * 1024) {
            if !c.is_whitespace() {
                offsets.push((plain.len(), i));
                plain.push(c);
            }
        }
        offsets.push((plain.len(), body.len()));
        let mut start = 0;
        let html = &self.layout.text;
        for (url, at) in &self.layout.marks {
            let Some(host) = url.domain() else { continue };
            let Some(index) = self
                .urls
                .get(&(Kind::Image, host.to_owned()))
                .and_then(|urls| urls.iter().position(|u| u == url))
            else {
                continue;
            };
            let pos = locate(html, *at, &plain, start);
            start = pos;
            let i = offsets.partition_point(|(n, _)| *n < pos);
            result.push((
                if pos == 0 && !html.is_empty() {
                    0
                } else {
                    offsets[i].1
                },
                host.to_owned(),
                index,
            ));
        }
        result
    }
}

/// 将图片标记关联到当前正文位置。
fn locate(html: &str, at: usize, plain: &str, start: usize) -> usize {
    if html.is_empty() {
        return plain.len();
    }
    if html == plain {
        return at;
    }
    if at == 0 {
        return 0;
    }
    if at == html.len() {
        return plain.len();
    }
    let before = &html[html.ceil_char_boundary(at.saturating_sub(60))..at];
    let after = &html[at..html.floor_char_boundary((at + 60).min(html.len()))];
    let both = &html[at - before.len()..at + after.len()];
    let from = plain.ceil_char_boundary(start.saturating_sub(before.len()));
    if let Some(i) = plain[from..].find(both) {
        return from + i + before.len();
    }
    if let Some(i) = plain[start..].find(after) {
        return start + i;
    }
    if let Some(i) = plain[from..].find(before) {
        return from + i + before.len();
    }
    // 无法匹配的替代正文放到末尾，保留完整文本和图片顺序。
    plain.len()
}
