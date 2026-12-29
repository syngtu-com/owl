//! 用户在邮件工作区执行的操作。后台分析、自动化和清理缓存不经过此入口。
//! @author Andersen
use crate::model::Account;
use serde::{Deserialize, Serialize};

/// 本机操作联动到服务商的可选范围。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkSettings {
    /// 是否允许同步本地变更。
    pub enabled: bool,
    /// 星标联动开关。
    pub star: bool,
    /// 已读状态联动开关。
    pub seen: bool,
    /// 归档联动开关。
    pub archive: bool,
    /// 移入废纸篓联动开关。
    pub trash: bool,
    /// 垃圾邮件联动开关。
    pub junk: bool,
    /// 手动操作是否需要先确认，顺序对应 Operation::slot。
    pub confirm: [bool; 5],
}
impl Default for LinkSettings {
    /// 初始化各项联动偏好。
    fn default() -> Self {
        Self {
            enabled: false,
            star: true,
            seen: true,
            archive: true,
            trash: false,
            junk: false,
            confirm: [false; 5],
        }
    }
}
/// 待同步到邮箱服务商的动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    /// 修改星标状态。
    Star(bool),
    /// 修改已读状态。
    Seen(bool),
    /// 移到归档目录。
    Archive(bool),
    /// 移入或恢复废纸篓。
    Trash(bool),
    /// 调整垃圾邮件标记。
    Junk(bool),
}
impl Operation {
    /// 定位操作在配置中的固定位置。
    pub fn slot(self) -> usize {
        match self {
            Self::Star(_) => 0,
            Self::Seen(_) => 1,
            Self::Archive(_) => 2,
            Self::Junk(_) => 3,
            Self::Trash(_) => 4,
        }
    }
    /// 描述本次联动动作。
    pub fn label(self) -> &'static str {
        match self {
            Self::Star(true) => "添加星标",
            Self::Star(false) => "取消星标",
            Self::Seen(true) => "标为已读",
            Self::Seen(false) => "标为未读",
            Self::Archive(true) => "移至归档",
            Self::Junk(true) => "移至垃圾邮件",
            Self::Trash(true) => "移至已删除",
            Self::Archive(false) | Self::Junk(false) => "移回收件箱",
            Self::Trash(false) => "恢复到原文件夹",
        }
    }
    /// 说明对服务器邮件的影响。
    pub fn impact(self) -> &'static str {
        match self {
            Self::Star(_) | Self::Seen(_) => "只更新标记，可撤销",
            Self::Trash(true) | Self::Junk(true) => "可在服务商清理前恢复，可能被定期清空",
            _ => "移动原邮件，可在服务商端移回",
        }
    }
}
impl LinkSettings {
    /// 同时核对总开关和动作开关。
    pub fn allows(self, op: Operation) -> bool {
        self.enabled
            && match op {
                Operation::Star(_) => self.star,
                Operation::Seen(_) => self.seen,
                Operation::Archive(_) => self.archive,
                Operation::Trash(_) => self.trash,
                Operation::Junk(_) => self.junk,
            }
    }
}

/// 本地邮件 ID 永久不变。移动后服务端会重新分配 UID，另外保存新定位。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// 服务器文件夹名称。
    pub folder: String,
    /// 服务器邮箱的标识有效期代号。
    pub validity: u32,
    /// 文件夹内的唯一邮件编号。
    pub uid: u32,
    /// 删除前的原始位置。
    pub before_trash: Option<String>,
}
impl Location {
    /// 从下载编号恢复服务器位置。
    pub fn original(id: &str) -> Option<Self> {
        let (prefix, uid) = id.rsplit_once('-')?;
        let (prefix, validity) = prefix.rsplit_once('-')?;
        let folder = if prefix == "imap" {
            "INBOX"
        } else {
            prefix.strip_prefix("sent-")?
        };
        let uid = uid.parse().ok()?;
        let validity = validity.parse().ok()?;
        if folder.is_empty() || folder.chars().any(char::is_control) || uid == 0 || validity == 0 {
            return None;
        }
        Some(Self {
            folder: folder.into(),
            validity,
            uid,
            before_trash: None,
        })
    }
    /// 根据原始位置重建本地缓存编号。
    pub fn download_id(&self) -> String {
        let prefix = if self.folder.eq_ignore_ascii_case("INBOX") {
            "imap".into()
        } else {
            format!("sent-{}", self.folder)
        };
        format!("{prefix}-{}-{}", self.validity, self.uid)
    }
}

/// 同一轮收信里服务器明确返回的连续序号窗口，不能用窗口外的缺失推断移动。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// 服务端文件夹原名，不能只用本地归类区分自定义目录。
    pub folder: String,
    /// 此文件夹映射到的本地目录。
    pub kind: crate::model::Folder,
    /// UIDVALIDITY 变化后不沿用旧标识。
    pub validity: u32,
    /// 窗口内最小可验证 UID。包含全夹时为 1。
    pub first_uid: u32,
    /// 包括过大邮件等未下载内容的 UID。
    pub uids: std::collections::HashSet<u32>,
    /// 明确带有已读标记的 UID。缺少标记不等价于明确要求改为未读。
    pub seen: std::collections::HashSet<u32>,
}

/// 等待执行的联动任务。
pub struct Pending {
    /// 排队次序标识。
    pub seq: i64,
    /// 任务绑定的邮箱。
    pub account: Account,
    /// 本机邮件编号。
    pub mail_id: String,
    /// 当前服务器位置。
    pub location: Location,
    /// 需要同步的操作。
    pub operation: Operation,
    /// 账号的凭据引用。
    pub credential: String,
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 仅解析远程编号且保留已发送目录名称。
    #[test]
    fn accepts_only_remote_ids_and_preserves_sent_names() {
        for id in ["imap-23-45", "sent-Sent-Items-14-67"] {
            assert_eq!(Location::original(id).unwrap().download_id(), id);
        }
        for id in [
            "local-1",
            "imap-0-1",
            "imap-2-1:8",
            "sent--2-3",
            "sent-abc\r\n-1-2",
            "draft-2-3",
        ] {
            assert!(Location::original(id).is_none());
        }
        assert!(!LinkSettings::default().allows(Operation::Star(true)));
    }
}
