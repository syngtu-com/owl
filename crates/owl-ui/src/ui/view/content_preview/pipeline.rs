//! 读缓存、同步索引、原信核对与下载分开。窗口线程只接收静态图片，不接触请求地址。
//! @author Andersen
use super::*;
use crate::store::pictures::{Asset, Document, Pixels};

/// 将已解码的图片按原信序号转换为界面资源。
fn display(images: Pixels) -> Pictures {
    images
        .into_iter()
        .map(|(index, b)| (index, Arc::new(Image::from_bytes(ImageFormat::Png, b))))
        .collect()
}

impl Owl {
    /// 核对当前授权后恢复本机可复用图片。
    pub(super) fn restore_pictures(
        &mut self,
        token: Uuid,
        doc: Document,
        items: Vec<(Item, Vec<Asset>)>,
        cx: &mut Context<Self>,
    ) {
        let task = self.db.cached_pictures(doc, items);
        let job = self.runtime.spawn(async move {
            let cached = task.await.ok()?.ok()?;
            // 本地数据库也不能直接向 GPUI 提供任意格式的位图。
            tokio::task::spawn_blocking(move || {
                cached
                    .into_iter()
                    .filter_map(|(item, mut pics)| {
                        for (_, data) in &mut pics {
                            *data = protocol::inline_png(data).ok()?;
                        }
                        Some((item, display(pics)))
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .ok()
        });
        self.content_preview.as_mut().unwrap().loading = Some(job.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = job.await.ok().flatten().unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let Some((_, mail)) = this.current_content(token) else {
                    return;
                };
                let loaded = result
                    .into_iter()
                    .filter(|(i, _)| {
                        !mail.restricted()
                            && mail.folder != Folder::Spam
                            && this.content_decision(mail, i) == Decision::Allow
                    })
                    .collect::<Vec<_>>();
                let p = this.content_preview.as_mut().unwrap();
                p.loading = None;
                for (item, pics) in loaded {
                    p.inline.attempted.push(item.host.clone());
                    p.pictures.push((item, pics));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 按受信任来源批量加载并丢弃过期预览结果。
    pub(super) fn load_trusted(&mut self, token: Uuid, items: Vec<Item>, cx: &mut Context<Self>) {
        let p = self.content_preview.as_mut().unwrap();
        let Some(src) = p.sources.clone() else { return };
        for i in &items {
            p.inline.attempted.push(i.host.clone());
            p.inline.batch.push(i.host.clone());
        }
        for _ in &items {
            self.log_content(Kind::Image, "请求图片", cx);
        }
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let job = self.runtime.spawn(async move {
            let mut jobs = tokio::task::JoinSet::new();
            for item in items {
                if jobs.len() >= 2 {
                    jobs.join_next().await;
                }
                let src = src.clone();
                let tx = tx.clone();
                jobs.spawn(async move {
                    let data = src
                        .load_indexed(Kind::Image, &item.host)
                        .await
                        .unwrap_or_default();
                    let _ = tx.send((item, data)).await;
                });
            }
            while jobs.join_next().await.is_some() {}
        });
        self.content_preview.as_mut().unwrap().loading = Some(job.abort_handle());
        cx.spawn(async move |this, cx| {
            while let Some((item, data)) = rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    let Some((p, m)) = this.current_content(token) else {
                        return;
                    };
                    if this.content_decision(m, &item) != Decision::Allow || data.is_empty() {
                        return;
                    }
                    if let Some(src) = &p.sources
                        && !src.is_local()
                        && src.web == m.web
                        && data.len() == item.count
                        && let Some(doc) = Document::new(m)
                    {
                        let keys = src.static_keys(&item.host);
                        drop(this.db.put_pictures(doc, item.clone(), keys, data.clone()));
                    }
                    let p = this.content_preview.as_mut().unwrap();
                    p.inline.batch.retain(|h| h != &item.host);
                    p.pictures.push((item, display(data)));
                    cx.notify();
                });
            }
            let _ = job.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.content_preview.as_mut().filter(|p| p.token == token) {
                    p.inline.batch.clear();
                    p.loading = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
