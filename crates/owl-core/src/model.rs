//! 邮箱身份、邮件及本地视图规则。密码不属于可序列化的账号信息。
//! @author Andersen
/// 本次连接凭据。禁止序列化、打印或将令牌降级为密码登录。
pub enum MailAuth {
    /// 密码类认证材料。
    Password(String),
    /// 短期访问令牌。
    Bearer(String),
}
impl Drop for MailAuth {
    /// 离开使用范围后清理认证材料。
    fn drop(&mut self) {
        use zeroize::Zeroize;
        match self {
            Self::Password(s) | Self::Bearer(s) => s.zeroize(),
        }
    }
}
pub mod markup;
pub mod reading;
pub use crate::providers::{
    CUSTOM, MailGlyph, MailIcon, MailProvider, MailTone, OUTLOOK, PROVIDERS,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// 唯一邮箱及其收发服务器。
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Account {
    /// 账号登录地址。
    pub email: String,
    /// 收信服务器主机。
    pub imap: String,
    /// 发信服务器主机。
    pub smtp: String,
}

impl Account {
    /// 返回用于显示的邮箱地址。
    pub fn address(&self) -> &str {
        &self.email
    }
    /// 以地址和收信主机组合定位本地数据。
    pub fn key(&self) -> String {
        format!("{}|{}", self.email, self.imap)
    }
}

/// 邮件缓存继续沿用首版的地址与 IMAP 主机组合键。
#[derive(Clone, Serialize, Deserialize)]
pub struct Profiles {
    /// 各邮箱的网络路由选择，不包含代理认证材料。
    #[serde(default)]
    pub network: crate::network::Network,
    /// 按配置顺序保存的账号。
    pub accounts: Vec<Account>,
    /// 当前账号的列表索引。
    pub active: usize,
    /// 是否合并显示多个邮箱。
    #[serde(default = "default_unified")]
    pub unified: bool,
    /// 已停用的邮箱键。
    #[serde(default)]
    disabled: HashSet<String>,
    /// 统一视图留空代表全部，否则只展示勾选的邮箱。独立于同步和发件权限。
    #[serde(default)]
    selection: HashSet<String>,
    /// 只保存系统凭据的随机索引，不存储授权码。
    #[serde(default)]
    pub vault: HashMap<String, String>,
    /// 各邮箱的服务商联动选项。
    #[serde(default)]
    pub links: HashMap<String, crate::link::LinkSettings>,
    /// 绑定的服务商预设标识。
    #[serde(default)]
    providers: HashMap<String, String>,
    /// 自定义账号的图标选择。
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    custom_icons: HashMap<String, MailIcon>,
}

/// 恢复缺省的合并显示偏好。
fn default_unified() -> bool {
    true
}

impl Profiles {
    /// 枚举仍可使用的账号及原始下标。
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

    /// 判断当前是否选择全部启用邮箱。
    pub fn all_selected(&self) -> bool {
        self.unified && self.selection.is_empty()
    }

    /// 统计筛选后可见的邮箱数量。
    pub fn visible_count(&self) -> usize {
        if self.all_selected() {
            self.enabled().count()
        } else if self.unified {
            self.selection.len()
        } else {
            usize::from(self.current().is_some())
        }
    }

    /// 恢复查看全部可用邮箱。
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

    /// 切换统一视图中的单个账号。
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

    /// 切换账号是否参与业务处理。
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

    /// 判断邮箱是否属于当前视图。
    pub fn includes(&self, a: &Account) -> bool {
        if self.unified {
            (self.selection.is_empty() || self.selection.contains(&a.key()))
                && self.enabled().any(|(_, x)| x == a)
        } else {
            self.current() == Some(a)
        }
    }

    /// 按邮件归属找回对应账号。
    pub fn owner(&self, mail: &Mail) -> Option<&Account> {
        self.accounts.iter().find(|a| a.key() == mail.owner)
    }

    /// 从允许的账号中选择发件身份。
    pub fn sender(&self, i: usize) -> Option<&Account> {
        self.enabled().find(|(j, _)| *j == i).map(|(_, a)| a)
    }

    /// 将单邮箱设置升级到多账号格式。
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
            network: Default::default(),
            accounts,
        }
    }

    /// 解析当前邮箱采用的服务商预设。
    pub fn provider(&self, account: &Account) -> MailProvider {
        self.providers
            .get(&account.key())
            .and_then(|id| MailProvider::by_id(id))
            .unwrap_or_else(|| MailProvider::detect(account))
    }
    /// 读取自定义邮箱标识。
    pub fn custom_icon(&self, account: &Account) -> MailIcon {
        self.custom_icons
            .get(&account.key())
            .copied()
            .unwrap_or_default()
    }
    /// 保留用户选择的服务商和图标。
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
    /// 返回当前活动邮箱。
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

    /// 校验并调整当前选中的账号。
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
                self.network.clear_account(&old.key());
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

    /// 移除配置并修正剩余账号的选择状态。
    pub fn remove(&mut self, index: usize) -> anyhow::Result<()> {
        anyhow::ensure!(index < self.accounts.len(), "无法移除此邮箱");
        let old = self.accounts.remove(index);
        self.disabled.remove(&old.key());
        self.links.remove(&old.key());
        self.network.clear_account(&old.key());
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

/// 实际邮件目录与聚合视图。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Folder {
    /// 接收的邮件。
    #[default]
    Inbox,
    /// 未完成投递的草稿。
    Drafts,
    /// 已成功发送的邮件。
    Sent,
    /// 已归档的邮件。
    Archive,
    /// 可恢复的已删除邮件。
    Trash,
    /// 判定为垃圾的来信。
    Spam,
    /// 聚合有星标的邮件。
    Starred,
    /// 聚合尚未阅读的邮件。
    Unread,
    /// 聚合带附件的邮件。
    Files,
}

impl Folder {
    /// 显示目录名称。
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
    /// 判断邮件是否应出现在此视图。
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

/// 可延迟载入内容的本地附件。
#[derive(Clone, Serialize, Deserialize)]
pub struct File {
    /// 附件存储标识。
    pub id: String,
    /// 对用户展示的安全文件名。
    pub name: String,
    /// 附件长度，单位为字节。
    pub len: usize,
    /// 新文件在第一次落库后仅保留引用，列表不需要从 SQLite 读取二进制。
    #[serde(skip)]
    pub bytes: Option<Arc<Vec<u8>>>,
}
impl File {
    /// 生成独立编号并清理文件名中的路径。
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

/// 邮件内容和本机处理状态。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Mail {
    /// 邮件身份由所属邮箱缓存键与 id 共同确定，读取时从 SQLite 的 account 列恢复。
    #[serde(skip)]
    pub owner: String,
    /// 邮箱内唯一的邮件编号。
    pub id: String,
    /// 当前所在的实体目录。
    pub folder: Folder,
    /// 恢复操作使用的原目录。
    pub previous: Option<Folder>,
    /// 发件人显示名称。
    pub name: String,
    /// 发件人地址。
    pub from: String,
    /// 收件人列表。
    pub to: String,
    /// 抄送地址。
    pub cc: String,
    /// 邮件主题。
    pub subject: String,
    /// 可用于阅读和检索的正文。
    pub body: String,
    /// 邮件时间，单位为秒。
    pub time: i64,
    /// 是否尚未阅读。
    pub unread: bool,
    /// 是否加入星标视图。
    pub starred: bool,
    /// 是否仍需用户确认。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_confirmation: bool,
    /// 是否已经过垃圾邮件判定。
    #[serde(default)]
    pub spam_checked: bool,
    /// MIME 转纯文本后保留的结构特征。不保存 HTML、追踪地址或链接参数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html_signals: Option<crate::safety::Findings>,
    /// 仅供阅读。旧缓存为 None，回复、搜索和模型继续使用 body。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<Arc<reading::Body>>,
    /// 本机草稿末尾为独立原信块。旧草稿缺少此标记时由宿主兼容识别。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub original_quote: bool,
    /// 缓存的原信排版内容。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<Arc<reading::WebDocument>>,
    /// 解析缓存所用的布局格式版本。
    #[serde(default)]
    pub layout_version: u8,
    /// 仅本机草稿保留源文档。SMTP 编码只读取渲染结果和用户选择的附件。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<Arc<reading::MarkdownDraft>>,
    /// 已保存的风险检测记录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<crate::safety::Findings>,
    /// 模型给出的垃圾邮件判断。
    #[serde(default)]
    pub ai_spam: bool,
    /// 来自服务商垃圾邮件目录。用户重新分类或模型作出新判定后撤销此来源。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server_spam: bool,
    /// 扩展同步目录只供本机阅读，不允许向服务商写回操作。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server_read_only: bool,
    /// 服务端跨夹移动后递增。即使回到原目录也拒绝旧视图覆盖当前位置和来源。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_revision: Option<i64>,
    /// 原始 MIME 字节的 SHA-256。仅在收取事务内建立索引，不随邮件传出。
    #[serde(skip)]
    pub wire_digest: Option<[u8; 32]>,
    /// 随信附件索引。
    pub files: Vec<File>,
    /// 原始邮件头标识。
    pub message_id: String,
    /// 回复时优先使用的地址。
    pub reply_to: String,
    /// 所回复的原信标识。
    pub in_reply_to: String,
}
impl Mail {
    /// 为当前发件账号创建独立草稿。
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
    /// 提供缺少主题时的标题回退。
    pub fn title(&self) -> &str {
        if self.subject.trim().is_empty() {
            "(无主题)"
        } else {
            &self.subject
        }
    }
    /// 形成发件人显示文本。
    pub fn sender(&self) -> &str {
        if self.name.is_empty() {
            &self.from
        } else {
            &self.name
        }
    }
    /// 提取用于联系的发件信息。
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
    /// 在可检索字段中查找关键词。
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
    /// 判断邮件是否符合扫描条件。
    pub fn can_scan(&self) -> bool {
        self.folder == Folder::Inbox
            && !self.spam_checked
            && !self.restricted()
            && !self.security.as_ref().is_some_and(|s| s.trusted)
    }
    /// 删除不解除垃圾邮件的保护，只有明确恢复并重新分类才解除。
    pub fn is_junk(&self) -> bool {
        self.folder == Folder::Spam
            || (self.folder == Folder::Trash && self.previous == Some(Folder::Spam))
    }
    /// 仅当打开普通未读邮件时改变已读状态并返回 true，垃圾邮件须手动标记。
    pub fn mark_opened(&mut self) -> bool {
        !self.is_junk() && std::mem::take(&mut self.unread)
    }
    /// 将识别结果应用到本地状态。
    pub fn apply_verdict(&mut self, spam: bool) {
        if !self.can_scan() {
            return;
        }
        self.spam_checked = true;
        self.server_spam = false;
        if spam {
            self.folder = Folder::Spam;
            self.ai_spam = true;
        }
    }
    /// 切换垃圾邮件分类。
    pub fn toggle_spam(&mut self) {
        match self.folder {
            Folder::Inbox => self.folder = Folder::Spam,
            Folder::Spam => self.folder = Folder::Inbox,
            _ => return,
        }
        self.spam_checked = true;
        self.ai_spam = false;
        self.server_spam = false;
    }
    /// 移入废纸篓或还原原目录。
    pub fn trash_or_restore(&mut self) {
        if self.folder == Folder::Trash {
            self.folder = self.previous.take().unwrap_or_default()
        } else {
            self.previous = Some(self.folder);
            self.folder = Folder::Trash
        }
    }
    /// 生成回复或转发草稿。
    pub fn response(&self, account: &Account, forward: bool) -> Self {
        let header = format!(
            "-------- 原邮件 --------\n发件人：{}\n主题：{}\n\n",
            self.from,
            self.filtered(self.title())
        );
        self.response_with(account, forward, &header, "〔已屏蔽外链〕")
    }
    /// 引文头由调用端生成。收件地址、附件排除和正文脱敏沿用同一处理。
    pub fn response_with(
        &self,
        account: &Account,
        forward: bool,
        header: &str,
        marker: &str,
    ) -> Self {
        let mut m = Self::draft(account);
        let prefix = if forward { "Fwd: " } else { "Re: " };
        let subject = self.filtered_with(&self.subject, marker);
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
        m.body = format!("\n\n{header}{}", self.filtered_with(&self.body, marker));
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 垃圾邮件经过删除和还原始终保留未读，显式移回收件箱后才恢复打开即读。
    #[test]
    fn opening_junk_preserves_unread_until_reclassified() {
        let mut mail = Mail {
            folder: Folder::Spam,
            server_spam: true,
            unread: true,
            ..Mail::default()
        };
        for _ in 0..2 {
            assert!(!mail.mark_opened());
            assert!(mail.unread);
            mail.trash_or_restore();
        }
        assert!(!mail.mark_opened());
        mail.toggle_spam();
        assert!(!mail.server_spam);
        assert!(mail.mark_opened());
        assert!(!mail.unread);
        assert!(!mail.mark_opened());
    }
    /// 删除后排除聚合视图并保持可恢复。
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
    /// 回复和转发不能共用草稿编号。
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
    /// 过滤附件名称中的不安全路径。
    #[test]
    fn unsafe_attachment_paths_are_stripped() {
        assert_eq!(File::new("../../dir\\name.bin", vec![]).name, "name.bin");
        assert_eq!(File::new("../..", vec![]).name, "附件.bin");
    }
}
