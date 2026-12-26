//! 原信身份、链接核验和权限交互由宿主掌握。
//! @author Andersen
use super::*;
use owl_render::mail::kit::{Reader, Target};
/// 阅读器按所属账号、本地邮件标识和邮件头 Message-ID 核对原信。
#[derive(Clone)]
struct Message(String, String, String);
impl Message {
    /// 确认阅读器仍指向同一邮件。
    fn current<'a>(&self, owl: &'a Owl) -> Option<&'a Mail> {
        owl.selected_mail().filter(|m| {
            m.owner == self.0
                && m.id == self.1
                && m.message_id == self.2
                && !m.restricted()
                && m.folder != Folder::Spam
        })
    }
    /// 复核链接当前是否允许访问。
    fn allowed(&self, owl: &Owl, l: &Link) -> bool {
        l.visit
            && self.current(owl).is_some_and(|m| {
                !matches!(
                    owl.content_decision(m, &Item::new(Kind::Link, &l.host)),
                    Decision::Locked | Decision::Block
                )
            })
    }
}

/// 点击回调只保留弱引用，关闭窗口后失效。
pub(in super::super) fn reader(m: &Mail, cx: &Context<Owl>) -> Reader {
    let owner = cx.weak_entity();
    let key = Arc::new(Message(m.owner.clone(), m.id.clone(), m.message_id.clone()));
    Reader::new(
        (key.0.clone(), key.1.clone(), key.2.clone()),
        document_colors(),
        move |target, w, cx| {
            let _ = owner.update(cx, |this, cx| {
                this.follow_mail_link(key.clone(), target, w, cx)
            });
        },
    )
}
/// 根据原始编号和可见文字定位真实链接。
fn original(src: &Sources, index: u8, label: &str) -> Option<Link> {
    /// 递归检查编号与标签确实来自原信。
    fn contains(nodes: &[Node], index: u8, label: &str) -> bool {
        nodes.iter().any(|n| match n {
            Node::Line(runs) => runs
                .iter()
                .any(|r| r.anchor == Some(index) && r.text == label),
            Node::Group(_, _, children) => contains(children, index, label),
            _ => false,
        })
    }
    let Body::Html(nodes) = src.reading.as_ref() else {
        return None;
    };
    if !contains(nodes, index, label) {
        return None;
    }
    src.links.get(index as usize).cloned()
}
impl Owl {
    /// 在当前授权范围下准备打开外部链接。
    fn follow_mail_link(
        &mut self,
        key: Arc<Message>,
        target: &Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = key.current(self) else { return };
        let (slot, label) = match target {
            Target::Visible(url) => {
                self.confirm_mail_link(key, Link::inspect(url), w, cx);
                return;
            }
            Target::Original(slot, label) => (*slot, label),
        };
        if let Some(src) = self
            .content_preview
            .as_ref()
            .filter(|p| p.reader && p.matches(m))
            .and_then(|p| p.sources.as_ref())
        {
            self.confirm_mail_link(key, original(src, slot, label), w, cx);
            return;
        }
        let Some(account) = self
            .profiles
            .owner(m)
            .filter(|a| {
                protocol::simulated(a)
                    || (self.profiles.vault.contains_key(&m.owner)
                        && owl_app::link::Location::original(&m.id).is_some())
            })
            .cloned()
        else {
            self.status = "无法核对原信中的链接，请检查邮箱授权".into();
            cx.notify();
            return;
        };
        if self.busy {
            return;
        }
        // 复用当前阅读会话，换信即取消。来源查找不得引发重复的邮箱授权提示。
        let mut preview = Preview::new(m);
        preview.reader = true;
        let panel = self.content_preview.get_or_insert(preview);
        if !panel.reader || panel.key.0 != key.0 || panel.key.1 != key.1 || panel.loading.is_some()
        {
            self.status = "正在核对邮件来源，请稍后再试".into();
            cx.notify();
            return;
        }
        let token = panel.token;
        let job = self.runtime.spawn(image_sources(
            self.db.clone(),
            self.runtime.clone(),
            account,
            key.1.clone(),
            key.2.clone(),
        ));
        panel.loading = Some(job.abort_handle());
        let label = label.clone();
        self.status = "正在核对原信链接…".into();
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let source = job.await.ok().and_then(Result::ok);
            let _ = this.update_in(cx, |this, w, cx| {
                let Some(panel) = this.content_preview.as_mut().filter(|p| p.token == token) else {
                    return;
                };
                panel.loading = None;
                let Some(mail) = key.current(this) else {
                    return;
                };
                let link = source.as_ref().and_then(|s| original(s, slot, &label));
                // 只有排版与缓存一致时才能复用来源，避免将已授权的图片套到另一份排版上。
                if let Some(src) = source.filter(|s| s.web.is_some() && s.web == mail.web)
                    && let Some(p) = this.content_preview.as_mut()
                {
                    p.sources = Some(Arc::new(src));
                }
                this.confirm_mail_link(key, link, w, cx);
            });
        })
        .detach();
    }

    /// 用户确认后再次核对目标再交给系统。
    fn confirm_mail_link(
        &mut self,
        key: Arc<Message>,
        link: Option<Link>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = link.filter(|l| key.allowed(self, l)) else {
            self.status = "链接受限或无法核对，请在安全中心查看".into();
            cx.notify();
            return;
        };
        self.status = "请核对实际链接地址".into();
        cx.notify();
        let result = w.prompt(
            PromptLevel::Info,
            &format!("在浏览器中打开 {}？", link.host),
            Some(&link.address),
            &["取消", "打开链接"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let confirmed = matches!(result.await, Ok(1));
            let _ = this.update(cx, |this, cx| {
                if key.current(this).is_none() {
                    return;
                }
                this.status = if confirmed && key.allowed(this, &link) {
                    this.record_content(
                        (key.0.clone(), key.1.clone()),
                        Kind::Link,
                        "确认打开外部链接",
                        cx,
                    );
                    cx.open_url(&link.address);
                    "已请求浏览器打开链接"
                } else {
                    "未打开链接"
                }
                .into();
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::model;
    use super::{Body, Link, Node, Sources, original};
    use model::reading::{Font, Run};
    /// 隐藏目标的链接须同时匹配文字和槽位。
    #[test]
    fn hidden_links_require_matching_label_and_slot() {
        let mut src = Sources::default();
        src.links
            .push(Link::inspect("https://example.org/docs").unwrap());
        src.reading = Body::Html(vec![Node::Line(vec![Run {
            font: Font::default(),
            text: "详情".into(),
            anchor: Some(0),
            href: None,
        }])])
        .into();
        assert!(original(&src, 0, "详情").unwrap().visit);
        assert!(original(&src, 0, "其他内容").is_none());
        assert!(original(&src, 1, "详情").is_none());
    }
}
