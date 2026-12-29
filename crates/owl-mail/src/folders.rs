//! 只读收信与手动联动共用目录识别。所有服务器名称仅在本次 LIST 范围内有效。
//! @author Andersen
use super::*;
use imap::types::{Name, NameAttribute};

/// 已选择的附加目录。默认仅检查收件箱、已发送和垃圾邮件。
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FolderSelection {
    /// 允许只读同步归档。
    pub archive: bool,
    /// 允许只读同步已删除。
    pub trash: bool,
    /// 用户明确选择的自定义目录摘要，不接受可直接执行的 IMAP 路径。
    pub custom: Vec<String>,
}

/// 再次同步时只能从当前账号的新列表中匹配原名。
pub fn folder_key(name: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(name.as_bytes()) {
        write!(&mut out, "{byte:02x}").expect("写入内存字符串");
    }
    out
}

/// 只解码 IMAP 修改版 UTF-7 的非 ASCII 片段，拒绝把编码控制符解释为目录分隔符。
fn utf7_piece(piece: &str) -> Option<String> {
    if piece.is_empty() {
        return Some("&".to_owned());
    }
    if !piece
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b','))
    {
        return None;
    }
    let mut base64 = piece.replace(',', "/");
    base64.extend(std::iter::repeat_n('=', (4 - base64.len() % 4) % 4));
    let bytes = mail_parser::decoders::base64::base64_decode(base64.as_bytes())?;
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_be_bytes)
        .collect::<Vec<_>>();
    let decoded = String::from_utf16(&units).ok()?;
    (!decoded.chars().any(|c| c.is_ascii())).then_some(decoded)
}

/// 目录名仅用作显示，身份匹配必须使用未经转码的服务商原名。
fn decoded_name(mut name: &str) -> String {
    let mut value = String::new();
    while let Some((text, rest)) = name.split_once('&') {
        value.push_str(text);
        if let Some((piece, tail)) = rest.split_once('-')
            && let Some(decoded) = utf7_piece(piece)
        {
            value.push_str(&decoded);
            name = tail;
        } else {
            value.push('&');
            name = rest;
        }
    }
    value.push_str(name);
    value
}

/// 不允许服务端通过不可见字符、方向切换或换行伪造其他目录。
fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
}

/// 设置中展示解码后的安全文本，异常编码保留为原文，不携带控制字符。
pub fn folder_label(name: &str) -> String {
    decoded_name(name)
        .chars()
        .filter(|&c| !unsafe_char(c))
        .take(256)
        .collect()
}

/// 单个目录的本轮处理结果。无真实目录名、邮件标识和服务商原文。
pub struct FolderResult {
    /// 导入到的本地目录。
    pub folder: Folder,
    /// 是否为用户单独选择的目录。
    pub custom: bool,
    /// 本轮成功解析的邮件数，尚未做存储层跨夹合并。
    pub added: usize,
    /// 本轮遗漏的邮件数。
    pub skipped: usize,
    /// 本机固定错误说明，绝不返回原始响应。
    pub error: Option<&'static str>,
}

/// 系统目录和用户授权的自定义目录分开处理，不能通过自定义绕过系统目录限制。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target<'a> {
    /// 登录后已选中的收件箱。
    Inbox,
    /// 服务商的发件副本。
    Sent,
    /// 服务商判定的垃圾邮件。
    Junk,
    /// 用户单独开启的归档。
    Archive,
    /// 用户单独开启的已删除。
    Trash,
    /// 用户明确选择的目录摘要。
    Custom(&'a str),
}

impl FolderSelection {
    /// 限制单次附加读取的目录数量，忽略重复授权。
    pub(super) fn targets(&self) -> impl Iterator<Item = Target<'_>> {
        let mut seen = HashSet::new();
        [Target::Junk, Target::Sent]
            .into_iter()
            .chain(self.archive.then_some(Target::Archive))
            .chain(self.trash.then_some(Target::Trash))
            .chain(
                self.custom
                    .iter()
                    .filter(move |key| seen.insert(key.as_str()))
                    .take(8)
                    .map(|key| Target::Custom(key)),
            )
    }
}

impl Target<'_> {
    /// 所有自定义目录只归入本地归档。
    pub(super) fn folder(self) -> Folder {
        match self {
            Self::Inbox => Folder::Inbox,
            Self::Sent => Folder::Sent,
            Self::Junk => Folder::Spam,
            Self::Archive | Self::Custom(_) => Folder::Archive,
            Self::Trash => Folder::Trash,
        }
    }

    /// 自定义目录必须逐一核对，不能与系统归档混用授权或扫描结果。
    pub(super) fn custom(self) -> bool {
        matches!(self, Self::Custom(_))
    }

    /// SPECIAL-USE 属性仅用于角色匹配；未标注时才允许别名回退。
    pub(super) fn role(self) -> &'static str {
        match self {
            Self::Inbox => "\\Inbox",
            Self::Sent => "\\Sent",
            Self::Junk => "\\Junk",
            Self::Archive => "\\Archive",
            Self::Trash => "\\Trash",
            Self::Custom(_) => "",
        }
    }

    /// 沿用英文、中文和 IMAP 修改版 UTF-7 别名，不按模糊子串命中。
    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Inbox => &["INBOX"],
            Self::Sent => &[
                "Sent",
                "Sent Items",
                "Sent Mail",
                "Sent Messages",
                "已发送",
                "已发送邮件",
                "寄件備份",
                "&XfJT0ZAB-",
                "&XfJT0ZABkK5O9g-",
                "&W8RO9lCZTv0-",
            ],
            Self::Junk => &[
                "Junk",
                "Junk E-mail",
                "Spam",
                "Junk Email",
                "垃圾邮件",
                "垃圾郵件",
                "&V4NXPpCuTvY-",
                "&V4NXPpD1TvY-",
            ],
            Self::Archive => &[
                "Archive", "Archives", "归档", "封存", "&X1JoYw-", "&XAFbWA-",
            ],
            Self::Trash => &[
                "Trash",
                "Deleted Items",
                "Deleted Messages",
                "Bin",
                "已删除",
                "已删除邮件",
                "废纸篓",
                "&XfJSIJZk-",
                "&XfJSIJZkkK5O9g-",
                "&Xp9+uHvT-",
                "&XfJSKpZkkPVO9g-",
            ],
            Self::Custom(_) => &[],
        }
    }

    /// 只有唯一、可选且用途明确的目录才可访问。冲突与目录缺失分别处理。
    pub(super) fn resolve(self, names: &[Name]) -> Result<Option<&str>, ()> {
        if let Self::Custom(key) = self {
            return Ok(available_names(names).find(|name| folder_key(name) == key));
        }
        let mut special = Vec::new();
        let mut fallback = Vec::new();
        for entry in names.iter().filter(|name| selectable(name)) {
            let name = entry.name();
            if has(entry, self.role()) {
                if ROLES
                    .iter()
                    .any(|&role| role != self.role() && has(entry, role))
                {
                    return Err(());
                }
                special.push(name);
                continue;
            }
            if ROLES.iter().any(|role| has(entry, role)) {
                continue;
            }
            // 保留原有已发送子目录兼容，其余只匹配根目录或 INBOX 的直接子目录。
            let leaf = entry
                .delimiter()
                .and_then(|sep| name.rsplit_once(sep))
                .filter(|(parent, _)| self == Self::Sent || parent.eq_ignore_ascii_case("INBOX"))
                .map_or(name, |(_, leaf)| leaf);
            if self
                .aliases()
                .iter()
                .any(|alias| leaf.eq_ignore_ascii_case(alias))
            {
                fallback.push(name);
            }
        }
        match if special.is_empty() {
            &fallback[..]
        } else {
            &special[..]
        } {
            [one] if unique(names, one) => Ok(Some(*one)),
            [] => Ok(None),
            _ => Err(()),
        }
    }
}

/// 系统角色互斥，聚合目录、草稿及其他保留用途也不能从自定义入口读入。
const ROLES: &[&str] = &[
    "\\Inbox",
    "\\Trash",
    "\\Junk",
    "\\Archive",
    "\\Sent",
    "\\Drafts",
    "\\All",
    "\\Flagged",
    "\\Important",
    "\\Spam",
    "\\AllMail",
];

/// 库只对部分大小写提供枚举，其余属性以不区分大小写的扩展名报告。
fn has(entry: &Name, role: &str) -> bool {
    entry
        .attributes()
        .iter()
        .any(|a| matches!(a, NameAttribute::Custom(s) if s.eq_ignore_ascii_case(role)))
}

/// 收件箱单独处理。拒绝不可选目录、无效名称和方向控制字符。
fn selectable(entry: &Name) -> bool {
    let name = entry.name();
    !name.trim().is_empty()
        && name.trim() == name
        && !name.contains(['*', '%', '"', '\\'])
        && !name.eq_ignore_ascii_case("INBOX")
        && !name.chars().any(unsafe_char)
        && !entry.attributes().contains(&NameAttribute::NoSelect)
        && !has(entry, "\\Noselect")
        && !has(entry, "\\NonExistent")
}

/// 同名条目可能携带冲突的用途，禁止按列表顺序猜测。
fn unique(names: &[Name], name: &str) -> bool {
    names
        .iter()
        .filter(|v| v.name().eq_ignore_ascii_case(name))
        .take(2)
        .count()
        == 1
}

/// 系统目录的常用别名也不能通过自定义入口二次授权。
fn reserved(leaf: &str) -> bool {
    [
        Target::Inbox,
        Target::Sent,
        Target::Junk,
        Target::Archive,
        Target::Trash,
    ]
    .iter()
    .flat_map(|target| target.aliases())
    .chain(
        [
            "Drafts",
            "Draft",
            "Outbox",
            "All",
            "All Mail",
            "All Messages",
            "Starred",
            "Flagged",
            "Important",
            "草稿",
            "草稿箱",
            "所有邮件",
            "所有郵件",
            "已加星标",
            "已加星號",
            "重要",
            "发件箱",
            "寄件匣",
            "已傳送",
            "已刪除",
            "已刪除郵件",
            "垃圾桶",
            "垃圾箱",
            "廢紙簍",
        ]
        .iter(),
    )
    .any(|alias| leaf.eq_ignore_ascii_case(alias))
}

/// 只允许普通列表属性。未知扩展可能表示聚合视图或其他专用目录。
fn ordinary(entry: &Name) -> bool {
    entry.attributes().iter().all(|attr| match attr {
        NameAttribute::Custom(value) => [
            "\\HasChildren",
            "\\HasNoChildren",
            "\\Subscribed",
            "\\Noinferiors",
            "\\Marked",
            "\\Unmarked",
        ]
        .iter()
        .any(|a| value.eq_ignore_ascii_case(a)),
        _ => true,
    })
}

/// 排除大小写、解码后重名和不可见字符；重名时不向设置提供其中任何一项。
pub(super) fn available_names(names: &[Name]) -> impl Iterator<Item = &str> {
    let mut labels = std::collections::HashMap::new();
    for entry in names.iter().filter(|n| n.name().len() <= 256) {
        let label = decoded_name(entry.name()).to_lowercase();
        labels
            .entry(label)
            .and_modify(|duplicate| *duplicate = true)
            .or_insert(false);
    }
    names
        .iter()
        .filter(move |entry| {
            let name = entry.name();
            if name.len() > 256 || !selectable(entry) || !ordinary(entry) {
                return false;
            }
            let decoded = decoded_name(name);
            if decoded.chars().any(unsafe_char)
                || decoded.trim() != decoded
                || labels.get(&decoded.to_lowercase()) != Some(&false)
            {
                return false;
            }
            let leaf = entry
                .delimiter()
                .and_then(|sep| decoded.rsplit_once(sep))
                .map_or(decoded.as_str(), |(_, leaf)| leaf);
            !leaf.trim().is_empty() && !reserved(leaf)
        })
        .map(Name::name)
        .take(128)
}
