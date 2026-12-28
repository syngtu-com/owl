//! 原信只引用已解析节点与获准的本地像素，不从写信窗口发起网络加载。
//! @author Andersen
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// 远程图片以精确主机和原始槽位区分。None 仅表示本地 CID。
type Slot = (Option<String>, usize);

fn slot(source: &ImageSource, index: usize) -> Slot {
    (
        match source {
            ImageSource::Embedded => None,
            ImageSource::Remote(host) => Some(host.clone()),
        },
        index,
    )
}

/// 收集所有本地槽位以排除重复转发，解码工作量单独设限。
fn scan(nodes: &[Node], slots: &mut BTreeSet<Slot>) {
    for node in nodes {
        match node {
            Node::Group(_, _, children) => scan(children, slots),
            Node::Image { source, index, .. } => {
                slots.insert(slot(source, *index));
            }
            _ => {}
        }
    }
}

/// 重建时移除所有外部图片引用。未加载或被拒绝的内容只发占位文字。
fn replace(nodes: &mut [Node], approved: &BTreeMap<Slot, usize>) {
    for node in nodes {
        match node {
            Node::Group(_, _, children) => replace(children, approved),
            Node::Image {
                source, index, alt, ..
            } => {
                if let Some(&i) = approved.get(&slot(source, *index)) {
                    *source = ImageSource::Embedded;
                    *index = i;
                } else {
                    *node = typeset::line(if alt.is_empty() {
                        "[原图未附带]".into()
                    } else {
                        format!("[原图未附带 · {alt}]")
                    });
                }
            }
            Node::Line(runs) => {
                for run in runs {
                    run.href = run.href.as_deref().and_then(web_link);
                    run.anchor = None;
                }
            }
            _ => {}
        }
    }
}

async fn local(d: &Application, f: &File, index: usize) -> Option<File> {
    if f.len > 4 * 1024 * 1024 || owl_app::safety::executable(&f.name) {
        return None;
    }
    let data = d.db.data(f.clone()).await.ok()?.ok()?;
    if data.len() != f.len {
        return None;
    }
    let png = tauri::async_runtime::spawn_blocking(move || mail::inline_png(&data))
        .await
        .ok()?
        .ok()?;
    Some(File::new(&format!("quoted-{}.png", index + 1), png))
}

fn reserve(files: &mut Vec<File>, remaining: &mut usize, file: File) -> Option<usize> {
    if files.len() >= 12 {
        return None;
    }
    *remaining = remaining.checked_sub(file.len)?;
    let i = files.len();
    files.push(file);
    Some(i)
}

fn safe_nodes(m: &Mail) -> Option<&[Node]> {
    if m.restricted() || m.folder == Folder::Spam {
        return None;
    }
    let Body::Html(nodes) = m.reading.as_deref()? else {
        return None;
    };
    (!nodes.is_empty()).then_some(nodes)
}

impl Original {
    /// 只处理来自当前邮件的结构化原文。未授权的 CID 不能借由转发变成普通附件。
    pub(super) async fn from_mail(
        s: &Session,
        d: &Application,
        m: &Mail,
        reply: &mut Mail,
        p: &Value,
    ) -> Option<Self> {
        let mut nodes = safe_nodes(m)?.to_vec();
        let mut slots = BTreeSet::new();
        scan(&nodes, &mut slots);
        let embedded: BTreeSet<_> = slots
            .iter()
            .filter(|(host, _)| host.is_none())
            .filter_map(|(_, i)| m.files.get(*i).map(|f| f.id.as_str()))
            .collect();
        reply.files.retain(|f| !embedded.contains(f.id.as_str()));
        let allowed = !embedded.is_empty() && reader::can_quote_local(d, m).await;
        let mut files = vec![];
        let mut approved = BTreeMap::new();
        let mut remaining = mail::MAX_BYTES.saturating_sub(reply.files.iter().map(|f| f.len).sum());
        for (host, index) in slots.into_iter().take(32) {
            if files.len() >= 12 || remaining == 0 {
                break;
            }
            let file = match host.as_deref() {
                Some(host) => reader::quoted_remote(s, d, m, host, index, p).await,
                None if allowed && index < m.files.len() => local(d, &m.files[index], index).await,
                None => None,
            };
            if let Some(i) = file.and_then(|f| reserve(&mut files, &mut remaining, f)) {
                approved.insert((host, index), i);
            }
        }
        replace(&mut nodes, &approved);
        nodes.insert(
            0,
            typeset::line(format!(
                "-------- 原邮件 --------\n发件人：{}\n主题：{}\n\n",
                m.from,
                m.title()
            )),
        );
        reply.body.clear();
        Some(Self {
            pixels: files.iter().map(|f| f.bytes.clone()).collect(),
            node: Node::Group(Block::Quote, Style::default(), nodes),
            files,
        })
    }

    /// 旧草稿中的 CID 可能是 GIF。只解码预览所需的副本，不更改原图和持久化标识。
    pub(super) async fn restore_preview(&mut self, d: &Application, m: &Mail) {
        if self.files.is_empty() || !reader::can_quote_local(d, m).await {
            return;
        }
        let mut remaining = 8usize * 1024 * 1024;
        for (index, file) in self.files.iter().take(12).enumerate() {
            let data = local(d, file, index).await.and_then(|f| f.bytes);
            if let Some(bytes) = &data {
                let Some(next) = remaining.checked_sub(bytes.len()) else {
                    break;
                };
                remaining = next;
            }
            self.pixels.push(data);
        }
    }
    /// 编辑时只展示引文文本，图片和 HTML 留到预览。
    pub(super) fn summary(&self) -> Value {
        json!({"text":markup::plain(std::slice::from_ref(&self.node)).trim(),"images":self.files.len(),"deferred":true})
    }
    /// 图片只在打开时交付，重复引用也计入预览展开预算，避免重复放大 Base64。
    pub(super) fn view(&self) -> Value {
        let mut pictures = BTreeMap::new();
        let mut remaining = 8usize * 1024 * 1024;
        let html = mail::preview_html(&[], Some(&self.node), |source, i| {
            if *source != ImageSource::Embedded {
                return None;
            }
            let data = self.pixels.get(i)?.as_deref()?;
            if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
                return None;
            }
            remaining = remaining.checked_sub(data.len())?;
            pictures.entry(i).or_insert_with(|| STANDARD.encode(data));
            Some(i)
        })
        .ok();
        json!({"text":markup::plain(std::slice::from_ref(&self.node)).trim(),"images":self.files.len(),"html":html,"pictures":pictures})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(source: ImageSource, index: usize) -> Node {
        Node::Image {
            source,
            index,
            width: None,
            height: None,
            alt: "示例".into(),
        }
    }
    #[test]
    fn exact_host_slots_and_budget() {
        let a = image(ImageSource::Remote("a.invalid".into()), 0);
        let b = image(ImageSource::Remote("b.invalid".into()), 0);
        let mut nodes = vec![a.clone(), b, a, image(ImageSource::Embedded, 0)];
        let mut slots = BTreeSet::new();
        scan(&nodes, &mut slots);
        assert_eq!(slots.len(), 3);
        replace(
            &mut nodes,
            &BTreeMap::from([((Some("a.invalid".into()), 0), 2)]),
        );
        for n in [0, 2] {
            assert!(matches!(
                nodes[n],
                Node::Image {
                    source: ImageSource::Embedded,
                    index: 2,
                    ..
                }
            ));
        }
        assert_eq!(markup::plain(&nodes).matches("原图未附带").count(), 2);
        let mut files = vec![];
        let mut remaining = 12;
        assert!(
            reserve(
                &mut files,
                &mut remaining,
                File::new("big.png", vec![0; 13])
            )
            .is_none()
        );
        for i in 0..12 {
            assert_eq!(
                reserve(&mut files, &mut remaining, File::new("img.png", vec![1])),
                Some(i)
            );
        }
        assert!(reserve(&mut files, &mut remaining, File::new("extra.png", vec![])).is_none());
    }
    #[test]
    fn spam_never_quotes_layout() {
        let m = Mail {
            folder: Folder::Spam,
            reading: Some(Arc::new(Body::Html(vec![typeset::line("hidden".into())]))),
            ..Default::default()
        };
        assert!(safe_nodes(&m).is_none());
    }
}
