//! 仅供父子进程匿名管道使用的临时索引。不得写入日志、数据库或 WebView。
//! @author Andersen
use super::{Kind, Link, MAX_IMAGES, Sources, Url};
use anyhow::{Context, Result, ensure};
use owl_core::model::reading::{Body, ImageSource, Node, WebDocument};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// 静态正文及一次阅读所需的远程来源。不传入授权、网络配置或回调。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Index {
    /// 仅保留本封可用于定位普通图片的可见文本。
    text: String,
    /// 普通图片在地址表的序号及其 UTF-8 字节位置。
    marks: Vec<(usize, usize)>,
    /// 最终分组，待宿主重新核实域名和协议。
    urls: Vec<(Kind, String)>,
    /// 已去除凭据的链接、原主机和原访问限制。
    links: Vec<(String, String, bool)>,
    /// 是否有未收录的资源。
    omitted: bool,
    /// 原生排版树与邮件共享。
    reading: Arc<Body>,
    /// 仅回读时提供，旧版标记不离开沙箱。
    previous: Option<[u8; 32]>,
    /// 前端仍会单独清洗此受限排版。
    web: Option<Arc<WebDocument>>,
}

impl From<Sources> for Index {
    /// 排除已经按追踪或超限处理的图片标记。重复图片不重复传输地址。
    fn from(src: Sources) -> Self {
        let urls: Vec<_> = src
            .urls
            .into_iter()
            .flat_map(|((kind, _), items)| {
                items.into_iter().map(move |url| (kind, String::from(url)))
            })
            .collect();
        let marks: Vec<_> = src
            .layout
            .marks
            .into_iter()
            .filter_map(|(url, at)| {
                let n = urls
                    .iter()
                    .position(|(kind, addr)| *kind == Kind::Image && addr == url.as_str())?;
                Some((n, at))
            })
            .collect();
        Self {
            text: if marks.is_empty() {
                String::new()
            } else {
                src.layout.text
            },
            marks,
            urls,
            links: src
                .links
                .into_iter()
                .map(|l| (l.address, l.host, l.visit))
                .collect(),
            omitted: src.omitted,
            reading: src.reading,
            web: src.web,
            previous: src.previous,
        }
    }
}

impl Index {
    /// 不接受可调用对象或授权。按实际 URL 重建索引，拒绝重复或不安全的目标。
    pub(crate) fn restore(self, attachments: usize) -> Result<Sources> {
        ensure!(
            self.urls.len() <= MAX_IMAGES
                && self.marks.len() <= 48
                && self.links.len() <= 64
                && self.text.len() <= 2 * 1024 * 1024,
            "来源索引过大"
        );
        let mut src = Sources {
            reading: self.reading,
            web: self.web,
            previous: self.previous,
            omitted: self.omitted,
            ..Sources::default()
        };
        let mut entries = Vec::with_capacity(self.urls.len());
        for (kind, address) in self.urls {
            // URL 规范化后的百分号编码可能比 4096 字节的原始地址长。
            ensure!(kind.image() && address.len() <= 16 * 1024, "图片来源无效");
            let url = Url::parse(&address).ok().context("无效图片地址")?;
            let host = Sources::allowed_host(&url).context("无效图片来源")?;
            ensure!(
                url.fragment().is_none() && !entries.contains(&url),
                "图片来源重复或无效"
            );
            src.urls
                .entry((kind, host.to_owned()))
                .or_default()
                .push(url.clone());
            entries.push(url);
        }
        src.total = entries.len();
        src.layout.text = self.text;
        for (slot, at) in self.marks {
            let url = entries.get(slot).context("图片索引无效")?;
            ensure!(src.layout.text.is_char_boundary(at), "图片位置无效");
            let mark = src.mark_count();
            src.layout.marks.push((url.clone(), at));
            ensure!(src.picture(mark).is_some(), "图片类型不匹配");
        }
        for (address, host, visit) in self.links {
            ensure!(address.len() <= 16 * 1024, "链接过长");
            let mut link = if let Some(link) = Link::inspect(&address) {
                link
            } else {
                // 只保留旧的长编码链接供复核，不允许打开。
                let url = Url::parse(&address).ok().context("链接无效")?;
                ensure!(
                    matches!(url.scheme(), "http" | "https" | "ftp")
                        && url.username().is_empty()
                        && url.password().is_none(),
                    "链接无效"
                );
                Link {
                    host: String::new(),
                    address,
                    visit: false,
                }
            };
            link.visit &= visit && host == link.host;
            if host.is_empty() {
                link.host.clear();
            }
            src.links.push(link);
        }
        src.validate_layout(attachments)?;
        Ok(src)
    }
}

impl Sources {
    /// 校验冒用发信链接、无效引用及错误的字节偏移。网页端还会执行独立的二次清洗。
    fn validate_layout(&self, attachments: usize) -> Result<()> {
        let valid_picture = |source: &ImageSource, n: usize| match source {
            ImageSource::Embedded => n < attachments,
            ImageSource::Remote(host) => self
                .urls
                .get(&(Kind::Image, host.clone()))
                .is_some_and(|urls| n < urls.len()),
        };
        if let Some(web) = &self.web {
            ensure!(
                matches!(*self.reading, Body::Html(_))
                    && web.version == WebDocument::VERSION
                    && web.markup.len() <= 768 * 1024
                    && web.images.len() <= 128,
                "静态排版不匹配"
            );
            let mut start = 0;
            for (at, source, n) in &web.images {
                ensure!(
                    web.markup
                        .get(start..*at)
                        .is_some_and(|chunk| chunk.ends_with("<img"))
                        && valid_picture(source, *n),
                    "排版图片位置无效"
                );
                start = *at;
            }
        }
        if let Body::Html(nodes) = self.reading.as_ref() {
            let mut pending = vec![(nodes, 0)];
            while let Some((nodes, depth)) = pending.pop() {
                ensure!(depth <= 20, "正文结构过深");
                for node in nodes {
                    match node {
                        Node::Line(runs) => ensure!(
                            runs.iter().all(|r| r.href.is_none()
                                && r.anchor.is_none_or(|n| usize::from(n) < self.links.len())),
                            "链接索引无效"
                        ),
                        Node::Group(_, _, children) => pending.push((children, depth + 1)),
                        Node::Image { source, index, .. } => {
                            ensure!(valid_picture(source, *index), "图片索引无效")
                        }
                        Node::Divider => (),
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 不接收子进程提供的跨分组或错误的图片引用。
    #[test]
    fn validate_source_roles_offsets_and_slots() {
        let mut src = Sources::default();
        src.visible_text("示例");
        src.add(Kind::Image, "https://images.example/a.png");
        let mut index = Index::from(src);
        index.marks[0].1 = 1;
        assert!(index.restore(0).is_err());

        let mut index = Index::from(Sources::default());
        index
            .urls
            .push((Kind::Tracker, "https://images.example/a.png".to_owned()));
        index.marks.push((0, 0));
        assert!(index.restore(0).is_err());

        let mut index = Index::from(Sources::default());
        index
            .urls
            .push((Kind::Image, "http://images.example/a.png".to_owned()));
        assert!(index.restore(0).is_err());
    }

    /// 旧限制可保留或收紧，不允许通过返回值直接授予链接访问权限。
    #[test]
    fn untrusted_visit_flag_cannot_grant_access() {
        let mut index = Index::from(Sources::default());
        index.links.push((
            "http://images.example/".into(),
            "images.example".into(),
            true,
        ));
        index.links.push((
            "https://images.example/".into(),
            "images.example".into(),
            false,
        ));
        assert!(
            index
                .restore(0)
                .unwrap()
                .links
                .iter()
                .all(|link| !link.visit)
        );
    }
}
