//! 邮箱身份、邮件及本地视图规则。密码不属于可序列化的账号信息。
/// 本次连接凭据。禁止序列化、打印或将令牌降级为密码登录。
pub enum MailAuth {
    Password(String),
    Bearer(String),
}
impl Drop for MailAuth {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        match self {
            Self::Password(s) | Self::Bearer(s) => s.zeroize(),
        }
    }
}
pub mod reading;
pub use crate::providers::{
    CUSTOM, MailGlyph, MailIcon, MailProvider, MailTone, OUTLOOK, PROVIDERS,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Account {
    pub email: String,
    pub imap: String,
    pub smtp: String,
}

impl Account {
    pub fn address(&self) -> &str {
        &self.email
    }
    pub fn key(&self) -> String {
        format!("{}|{}", self.email, self.imap)
    }
}

/// 邮件缓存继续沿用首版的地址与 IMAP 主机组合键。
#[derive(Clone, Serialize, Deserialize)]
pub struct Profiles {
    pub accounts: Vec<Account>,
    pub active: usize,
    #[serde(default = "default_unified")]
    pub unified: bool,
    #[serde(default)]
    disabled: HashSet<String>,
    /// 统一视图留空代表全部，否则只展示勾选的邮箱。独立于同步和发件权限。
    #[serde(default)]
    selection: HashSet<String>,
    /// 只保存系统凭据的随机索引，不存储授权码。
    #[serde(default)]
    pub vault: HashMap<String, String>,
    #[serde(default)]
    pub links: HashMap<String, crate::link::LinkSettings>,
    #[serde(default)]
    providers: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    custom_icons: HashMap<String, MailIcon>,
}

fn default_unified() -> bool {
    true
}

impl Profiles {
    pub fn enabled(&self) -> impl Iterator<Item = (usize, &Account)> {
        self.accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| !self.disabled.contains(&a.key()))
    }

    /// 显示筛选只影响视图，后台处理可覆盖所有启用的真实邮箱。
    pub fn can_process(&self, owner: &str) -> bool {
        self.enabled().any(|(_, a)| a.key() == owner)
    }

    pub fn all_selected(&self) -> bool {
        self.unified && self.selection.is_empty()
    }

    pub fn visible_count(&self) -> usize {
        if self.all_selected() {
            self.enabled().count()
        } else if self.unified {
            self.selection.len()
        } else {
            usize::from(self.current().is_some())
        }
    }

    pub fn all(&mut self) {
        self.selection.clear();
        let first = self.enabled().next().map(|(i, _)| i);
        if let Some(i) = first {
            if !self.enabled().any(|(j, _)| j == self.active) {
                self.active = i;
            }
            self.unified = true;
        } else {
            self.active = 0;
            self.unified = false;
        }
    }

    /// 将勾选项归一为单选、多选或全选，并保证默认发件人在当前视图内。
    pub fn restore_view(&mut self) {
        if !self.unified {
            self.selection.clear();
            if self.current().is_none() {
                self.all();
            }
            return;
        }
        if self.selection.is_empty() {
            self.all();
            return;
        }
        let selected: Vec<_> = self
            .enabled()
            .filter(|(_, a)| self.selection.contains(&a.key()))
            .map(|(i, _)| i)
            .collect();
        if selected.is_empty() || selected.len() == self.enabled().count() {
            self.all();
        } else {
            if !selected.contains(&self.active) {
                self.active = selected[0];
            }
            self.unified = selected.len() > 1;
            self.selection = if self.unified {
                selected.iter().map(|&i| self.accounts[i].key()).collect()
            } else {
                HashSet::new()
            };
        }
    }

    pub fn toggle_visible(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.enabled().any(|(i, _)| i == index),
            "请选择已启用的邮箱"
        );
        let mut keys: HashSet<_> = self
            .enabled()
            .filter(|(_, a)| self.includes(a))
            .map(|(_, a)| a.key())
            .collect();
        let key = self.accounts[index].key();
        if !keys.remove(&key) {
            keys.insert(key);
        }
        anyhow::ensure!(!keys.is_empty(), "请至少保留一个邮箱");
        self.unified = true;
        self.selection = keys;
        self.restore_view();
        Ok(())
    }

    pub fn toggle(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(index < self.accounts.len(), "未找到邮箱");
        let key = self.accounts[index].key();
        if !self.disabled.remove(&key) {
            self.disabled.insert(key);
        }
        if self.selection.is_empty() {
            self.all();
        } else {
            self.restore_view();
        }
        Ok(())
    }

    pub fn includes(&self, a: &Account) -> bool {
        if self.unified {
            (self.selection.is_empty() || self.selection.contains(&a.key()))
                && self.enabled().any(|(_, x)| x == a)
        } else {
            self.current() == Some(a)
        }
    }

    pub fn owner(&self, mail: &Mail) -> Option<&Account> {
        self.accounts.iter().find(|a| a.key() == mail.owner)
    }

    pub fn sender(&self, i: usize) -> Option<&Account> {
        self.enabled().find(|(j, _)| *j == i).map(|(_, a)| a)
    }

    pub fn from_legacy(account: Account) -> Self {
        let accounts: Vec<_> = (!account.email.is_empty())
            .then_some(account)
            .into_iter()
            .collect();
        Self {
            active: 0,
            unified: !accounts.is_empty(),
            disabled: HashSet::new(),
            selection: HashSet::new(),
            vault: HashMap::new(),
            links: HashMap::new(),
            providers: HashMap::new(),
            custom_icons: HashMap::new(),
            accounts,
        }
    }

    pub fn provider(&self, account: &Account) -> MailProvider {
        self.providers
            .get(&account.key())
            .and_then(|id| MailProvider::by_id(id))
            .unwrap_or_else(|| MailProvider::detect(account))
    }
    pub fn custom_icon(&self, account: &Account) -> MailIcon {
        self.custom_icons
            .get(&account.key())
            .copied()
            .unwrap_or_default()
    }
    pub fn save_provider(
        &mut self,
        index: Option<usize>,
        account: Account,
        p: MailProvider,
        icon: MailIcon,
    ) -> anyhow::Result<usize> {
        let i = self.upsert(index, account)?;
        let key = self.accounts[i].key();
        if p == CUSTOM && icon != MailIcon::default() {
            self.custom_icons.insert(key.clone(), icon);
        } else {
            self.custom_icons.remove(&key);
        }
        self.providers.insert(key, p.id.into());
        Ok(i)
    }
    pub fn current(&self) -> Option<&Account> {
        self.sender(self.active)
    }

    /// 旧格式首项是空地址占位，身份以邮箱和 IMAP 主机为准。只迁移配置，不改写历史邮件。
    pub fn restore_accounts(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.active < self.accounts.len() || (self.accounts.is_empty() && self.active == 0),
            "本地邮箱配置无效"
        );
        if self.accounts.first() == Some(&Account::default()) {
            self.remove(0)?;
        }
        anyhow::ensure!(
            self.accounts.iter().all(|a| !a.email.trim().is_empty()),
            "本地邮箱地址无效"
        );
        self.restore_view();
        Ok(())
    }

    pub fn select(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(index < self.accounts.len(), "未找到该邮箱");
        anyhow::ensure!(self.enabled().any(|(i, _)| i == index), "该邮箱已停用");
        self.unified = false;
        self.selection.clear();
        self.active = index;
        Ok(())
    }

    /// 在操作副本上修改。主窗口在 SQLite 成功提交后才替换当前配置。
    pub fn upsert(&mut self, index: Option<usize>, account: Account) -> anyhow::Result<usize> {
        anyhow::ensure!(!account.email.trim().is_empty(), "请填写邮箱地址");
        anyhow::ensure!(
            !self
                .accounts
                .iter()
                .enumerate()
                .any(|(i, a)| Some(i) != index && a.email.eq_ignore_ascii_case(&account.email)),
            "此邮箱已添加，请编辑已有配置"
        );
        if let Some(i) = index {
            anyhow::ensure!(i < self.accounts.len(), "无法编辑此邮箱");
            let old = &self.accounts[i];
            if old != &account {
                self.providers.remove(&old.key());
                self.custom_icons.remove(&old.key());
                self.vault.remove(&old.key());
                self.links.remove(&old.key());
                if self.selection.remove(&old.key()) {
                    self.selection.insert(account.key());
                }
                if self.disabled.remove(&old.key()) {
                    self.disabled.insert(account.key());
                }
            }
            self.accounts[i] = account;
            Ok(i)
        } else {
            self.accounts.push(account);
            self.all();
            Ok(self.accounts.len() - 1)
        }
    }

    pub fn remove(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(index < self.accounts.len(), "无法移除此邮箱");
        let old = self.accounts.remove(index);
        self.disabled.remove(&old.key());
        self.links.remove(&old.key());
        self.providers.remove(&old.key());
        self.custom_icons.remove(&old.key());
        self.vault.remove(&old.key());
        if self.active == index {
            self.active = 0;
            self.unified = true;
        } else if self.active > index {
            self.active -= 1
        }
        self.restore_view();
        Ok(())
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Folder {
    #[default]
    Inbox,
    Drafts,
    Sent,
    Archive,
    Trash,
    Spam,
    Starred,
    Unread,
    Files,
}

impl Folder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inbox => "收件箱",
            Self::Drafts => "草稿箱",
            Self::Sent => "已发送",
            Self::Archive => "归档",
            Self::Trash => "已删除",
            Self::Spam => "垃圾箱",
            Self::Starred => "星标邮件",
            Self::Unread => "未读邮件",
            Self::Files => "带附件",
        }
    }
    pub fn matches(self, m: &Mail) -> bool {
        if matches!(m.folder, Self::Trash | Self::Spam) {
            return self == m.folder;
        }
        match self {
            Self::Starred => m.starred,
            Self::Unread => m.unread,
            Self::Files => !m.files.is_empty(),
            _ => self == m.folder,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct File {
    pub id: String,
    pub name: String,
    pub len: usize,
    /// 新文件在第一次落库后仅保留引用，列表不需要从 SQLite 读取二进制。
    #[serde(skip)]
    pub bytes: Option<Arc<Vec<u8>>>,
}
impl File {
    pub fn new(name: &str, data: Vec<u8>) -> Self {
        let name = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .trim_matches(['.', ' '])
            .chars()
            .filter(|c| !c.is_control() && !":*?\"<>|".contains(*c))
            .take(128)
            .collect::<String>();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: if name.is_empty() {
                "附件.bin".into()
            } else {
                name
            },
            len: data.len(),
            bytes: Some(Arc::new(data)),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Mail {
    /// 邮件身份由所属邮箱缓存键与 id 共同确定，读取时从 SQLite 的 account 列恢复。
    #[serde(skip)]
    pub owner: String,
    pub id: String,
    pub folder: Folder,
    pub previous: Option<Folder>,
    pub name: String,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub body: String,
    pub time: i64,
    pub unread: bool,
    pub starred: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_confirmation: bool,
    #[serde(default)]
    pub spam_checked: bool,
    /// MIME 转纯文本后保留的结构特征。不保存 HTML、追踪地址或链接参数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html_signals: Option<crate::safety::Findings>,
    /// 仅供阅读。旧缓存为 None，回复、搜索和模型继续使用 body。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<Arc<reading::Body>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<Arc<reading::WebDocument>>,
    #[serde(default)]
    pub layout_version: u8,
    /// 仅本机草稿保留源文档。SMTP 编码只读取渲染结果和用户选择的附件。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<Arc<reading::MarkdownDraft>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<crate::safety::Findings>,
    #[serde(default)]
    pub ai_spam: bool,
    pub files: Vec<File>,
    pub message_id: String,
    pub reply_to: String,
    pub in_reply_to: String,
}
impl Mail {
    pub fn draft(account: &Account) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            owner: account.key(),
            folder: Folder::Drafts,
            from: account.address().into(),
            name: "我".into(),
            time: chrono::Local::now().timestamp(),
            ..Self::default()
        }
    }
    pub fn title(&self) -> &str {
        if self.subject.trim().is_empty() {
            "(无主题)"
        } else {
            &self.subject
        }
    }
    pub fn sender(&self) -> &str {
        if self.name.is_empty() {
            &self.from
        } else {
            &self.name
        }
    }
    pub fn contact(&self) -> &str {
        if matches!(self.folder, Folder::Sent | Folder::Drafts) {
            if self.to.is_empty() {
                "未填写收件人"
            } else {
                &self.to
            }
        } else {
            self.sender()
        }
    }
    pub fn contains(&self, query: &str) -> bool {
        query.is_empty()
            || [
                &self.name,
                &self.from,
                &self.to,
                &self.cc,
                &self.subject,
                &self.body,
            ]
            .into_iter()
            .chain(self.files.iter().map(|f| &f.name))
            .any(|s| s.to_lowercase().contains(query))
    }
    pub fn can_scan(&self) -> bool {
        self.folder == Folder::Inbox
            && !self.spam_checked
            && !self.restricted()
            && !self.security.as_ref().is_some_and(|s| s.trusted)
    }
    pub fn apply_verdict(&mut self, spam: bool) {
        if !self.can_scan() {
            return;
        }
        self.spam_checked = true;
        if spam {
            self.folder = Folder::Spam;
            self.ai_spam = true;
        }
    }
    pub fn toggle_spam(&mut self) {
        match self.folder {
            Folder::Inbox => self.folder = Folder::Spam,
            Folder::Spam => self.folder = Folder::Inbox,
            _ => return,
        }
        self.spam_checked = true;
        self.ai_spam = false;
    }
    pub fn trash_or_restore(&mut self) {
        if self.folder == Folder::Trash {
            self.folder = self.previous.take().unwrap_or_default()
        } else {
            self.previous = Some(self.folder);
            self.folder = Folder::Trash
        }
    }
    pub fn response(&self, account: &Account, forward: bool) -> Self {
        let mut m = Self::draft(account);
        let prefix = if forward { "Fwd: " } else { "Re: " };
        let subject = self.filtered(&self.subject);
        m.subject = if subject.starts_with(prefix) {
            subject.into_owned()
        } else {
            format!("{prefix}{subject}")
        };
        if forward {
            m.files = self
                .files
                .iter()
                .filter(|f| !self.restricted() || !crate::safety::executable(&f.name))
                .cloned()
                .collect()
        } else {
            m.to = if self.from == account.address() {
                self.to.clone()
            } else if self.reply_to.is_empty() {
                self.from.clone()
            } else {
                self.reply_to.clone()
            };
            m.in_reply_to = self.message_id.clone();
        }
        m.body = format!(
            "\n\n-------- 原邮件 --------\n发件人：{}\n主题：{}\n\n{}",
            self.from,
            self.filtered(self.title()),
            self.display_body()
        );
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_excluded_from_smart_views_and_restored_to_original() {
        let mut m = Mail {
            folder: Folder::Archive,
            unread: true,
            starred: true,
            files: vec![File::new("1.csv", vec![])],
            ..Mail::default()
        };
        m.trash_or_restore();
        assert!(Folder::Trash.matches(&m));
        for f in [Folder::Unread, Folder::Files, Folder::Starred] {
            assert!(!f.matches(&m))
        }
        m.trash_or_restore();
        assert_eq!(m.folder, Folder::Archive);
        assert!(Folder::Starred.matches(&m));
    }
    #[test]
    fn reply_and_forward_have_independent_draft_ids() {
        let mut m = crate::sample::letters().remove(0);
        m.reply_to = "reply@example.com".into();
        m.message_id = "old@example.com".into();
        let a = Account::default();
        let r = m.response(&a, false);
        let f = m.response(&a, true);
        assert_ne!(r.id, f.id);
        assert_eq!(r.in_reply_to, m.message_id);
        assert_eq!(r.to, m.reply_to);
        assert!(r.files.is_empty());
        assert!(f.to.is_empty());
        assert!(f.contains("印刷时间表"));
        assert!(f.contains("csv"));
    }
    #[test]
    fn unsafe_attachment_paths_are_stripped() {
        assert_eq!(File::new("../../dir\\name.bin", vec![]).name, "name.bin");
        assert_eq!(File::new("../..", vec![]).name, "附件.bin");
    }
}
