//! 仅保留已核对、仍获持续授权的普通图片和排版位置。没有原始 URL、访问令牌或一次授权。
//! @author Andersen
use super::*;
use model::reading::WebDocument;
use std::{
    sync::Weak,
    time::{Duration, Instant},
};

/// 内存图片缓存的总字节上限。
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// 自首次保存起计算的有效期限。
const TTL: Duration = Duration::from_secs(30 * 60);

/// 与同一原信绑定的缓存条目。
struct Entry {
    /// 邮箱与邮件编号的联合键。
    key: MailKey,
    /// 原信消息头标识。
    mid: String,
    /// 指向已核对文档的弱引用。
    document: Weak<WebDocument>,
    /// 当前可以持续复用的图片。
    images: Vec<(Item, Pictures)>,
    /// 版面与图片位置的映射。
    slots: Option<Vec<(usize, String, usize)>>,
    /// 本条目占用的字节数。
    bytes: usize,
    /// 首次入缓存的单调时间。
    created: Instant,
}

impl Entry {
    /// 核对文档身份与缓存有效期。
    fn matches(&self, m: &Mail) -> bool {
        self.key.0 == m.owner
            && self.key.1 == m.id
            && self.mid == m.message_id
            && m.web
                .as_ref()
                .is_some_and(|doc| self.document.ptr_eq(&Arc::downgrade(doc)))
    }
}

/// 首项缓存已获持续授权的普通图片，第二项记录近期核对过的原信来源。
#[derive(Default)]
pub(in crate::ui) struct PictureCache(Vec<Entry>, Vec<Recent>);

/// 近期已核对的原信来源。
struct Recent {
    /// 近期阅读的邮箱和邮件编号。
    key: MailKey,
    /// 关联的原始消息标识。
    mid: String,
    /// 可供本次预览复用的来源集合。
    source: Arc<Sources>,
    /// 获取来源时的时刻。
    time: Instant,
}

impl PictureCache {
    /// 只枚举邮件图片，避免影响图标、附件和写信窗口中的原始数据。
    pub(super) fn pictures(&self) -> impl Iterator<Item = &Pictures> {
        self.0
            .iter()
            .flat_map(|entry| entry.images.iter().map(|(_, pics)| pics))
    }

    /// 根据同步结果调整可复用内容。
    pub(in crate::ui) fn synced(&mut self, mail: &Mail, source: Sources) {
        if mail.restricted()
            || mail.folder != Folder::Inbox
            || mail.web.is_none()
            || mail.web != source.web
        {
            return;
        }
        self.1.retain(|r| r.time.elapsed() < TTL);
        if self.1.len() >= 12 {
            self.1.remove(0);
        }
        self.1.push(Recent {
            key: (mail.owner.clone(), mail.id.clone()),
            mid: mail.message_id.clone(),
            source: Arc::new(source),
            time: Instant::now(),
        });
    }
    /// 查询仍在有效期内的来源。
    pub(super) fn recent(&mut self, m: &Mail) -> Option<Arc<Sources>> {
        self.1.retain(|r| r.time.elapsed() < TTL);
        self.1
            .iter()
            .find(|r| {
                r.key.0 == m.owner
                    && r.key.1 == m.id
                    && r.mid == m.message_id
                    && r.source
                        .web
                        .as_ref()
                        .zip(m.web.as_ref())
                        .is_some_and(|(old, new)| Arc::ptr_eq(old, new))
            })
            .map(|r| r.source.clone())
    }

    /// 记录符合持续授权条件的图片和位置。
    pub(super) fn remember(&mut self, m: &Mail, p: &Preview, decide: impl Fn(&Item) -> Decision) {
        let Some(doc) = &m.web else { return };
        if !p.reader
            || !p.matches(m)
            || m.restricted()
            || m.is_junk()
            || p.sources
                .as_ref()
                .is_some_and(|s| s.web.as_ref() != Some(doc))
        {
            return;
        }
        let mut bytes = 0;
        let mut images = Vec::new();
        for (item, pics) in &p.pictures {
            if item.kind != Kind::Image
                || item.host.is_empty()
                || p.once.contains(item)
                || decide(item) != Decision::Allow
                || pics.is_empty()
                || pics.len() != item.count
            {
                continue;
            }
            // 已授权动画不跨阅读会话缓存，避免离开邮件后仍保留解码帧。
            if pics.iter().any(|(_, p)| p.bytes().starts_with(b"GIF8")) {
                continue;
            }
            let size: usize = pics.iter().map(|(_, pic)| pic.bytes().len()).sum();
            if size > MAX_BYTES - bytes {
                continue;
            }
            bytes += size;
            images.push((item.clone(), pics.clone()));
        }
        if images.is_empty() {
            return;
        }
        self.0.retain(|e| {
            !e.matches(m) && e.created.elapsed() < TTL && e.document.strong_count() > 0
        });
        while self.0.len() >= 256
            || self.0.iter().map(|e| e.bytes).sum::<usize>() + bytes > MAX_BYTES
        {
            self.0.remove(0);
        }
        self.0.push(Entry {
            key: p.key.clone(),
            mid: m.message_id.clone(),
            document: Arc::downgrade(doc),
            images,
            slots: p.inline.slots.clone(),
            bytes,
            created: Instant::now(),
        });
    }

    /// 复用前再次检查原信和当前规则。
    pub(super) fn restore(&mut self, m: &Mail, allowed: &[Item], p: &mut Preview) {
        self.0
            .retain(|e| e.created.elapsed() < TTL && e.document.strong_count() > 0);
        if !p.reader || !p.matches(m) || m.restricted() || m.is_junk() {
            return;
        }
        let Some(entry) = self.0.iter().find(|e| e.matches(m)) else {
            return;
        };
        for (item, pictures) in &entry.images {
            if let Some(current) = allowed
                .iter()
                .find(|i| i.kind == item.kind && i.host == item.host)
            {
                p.inline.attempted.push(item.host.clone());
                p.pictures.push((current.clone(), pictures.clone()));
            }
        }
        if !p.pictures.is_empty() {
            p.inline.slots = entry.slots.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, Decision, Folder, Image, ImageFormat, Item, Kind, Mail, PictureCache, Preview,
        Sources, TTL, WebDocument,
    };

    /// 准备带来源的测试文档。
    fn example() -> (Mail, Preview, Item) {
        let m = Mail {
            owner: "test".into(),
            id: "one".into(),
            web: Some(Arc::new(WebDocument::default())),
            ..Mail::default()
        };
        let mut src = Sources::default();
        src.web = m.web.clone();
        let mut p = Preview::new(&m);
        p.reader = true;
        p.sources = Some(Arc::new(src));
        let item = Item::new(Kind::Image, "images.example");
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1, 2]));
        p.pictures.push((item.clone(), vec![(0, image)]));
        p.inline.slots = Some(vec![(0, item.host.clone(), 0)]);
        (m, p, item)
    }

    /// 仅恢复当前仍获授权的已核验内容。
    #[test]
    fn only_restores_the_verified_document_under_current_authorization() {
        let (mut m, original, item) = example();
        let mut cache = PictureCache::default();
        cache.remember(&m, &original, |_| Decision::Allow);
        let restore = |cache: &mut PictureCache, m: &Mail, allowed: &[Item]| {
            let mut p = Preview::new(m);
            p.reader = true;
            cache.restore(m, allowed, &mut p);
            p
        };
        let items = &[item];
        assert!(restore(&mut cache, &m, &[]).pictures.is_empty());
        let loaded = restore(&mut cache, &m, items);
        assert_eq!(loaded.inline.attempted, ["images.example"]);
        assert_eq!(loaded.inline.slots, original.inline.slots);
        assert!(Arc::ptr_eq(
            &loaded.pictures[0].1[0].1,
            &original.pictures[0].1[0].1
        ));
        let mut other = m.clone();
        other.owner = "second".into();
        assert!(restore(&mut cache, &other, items).pictures.is_empty());
        other = m.clone();
        other.web = Some(Arc::new(WebDocument::default()));
        assert!(restore(&mut cache, &other, items).pictures.is_empty());
        m.folder = Folder::Spam;
        assert!(restore(&mut cache, &m, items).pictures.is_empty());
        m.trash_or_restore();
        assert!(restore(&mut cache, &m, items).pictures.is_empty());
        cache.0[0].created -= TTL;
        assert!(restore(&mut cache, &m, items).pictures.is_empty());
        assert!(cache.0.is_empty());
    }

    /// 临时图片、未授权来源和追踪资源不得留存。
    #[test]
    fn never_keeps_temporary_unapproved_or_tracking_images() {
        let (m, mut p, item) = example();
        let mut cache = PictureCache::default();
        cache.remember(&m, &p, |_| Decision::Ask);
        p.once.push(item);
        cache.remember(&m, &p, |_| Decision::Allow);
        p.once.clear();
        p.pictures[0].0.kind = Kind::Tracker;
        cache.remember(&m, &p, |_| Decision::Allow);
        assert!(cache.0.is_empty());
    }
}
