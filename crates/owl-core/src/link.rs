//! 用户在邮件工作区执行的操作。后台分析、自动化和清理缓存不经过此入口。
use crate::model::Account;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkSettings {
    pub enabled: bool,
    pub star: bool,
    pub seen: bool,
    pub archive: bool,
    pub trash: bool,
    pub junk: bool,
    /// 手动操作是否需要先确认，顺序对应 Operation::slot。
    pub confirm: [bool; 5],
}
impl Default for LinkSettings {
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Star(bool),
    Seen(bool),
    Archive(bool),
    Trash(bool),
    Junk(bool),
}
impl Operation {
    pub fn slot(self) -> usize {
        match self {
            Self::Star(_) => 0,
            Self::Seen(_) => 1,
            Self::Archive(_) => 2,
            Self::Junk(_) => 3,
            Self::Trash(_) => 4,
        }
    }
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
    pub fn impact(self) -> &'static str {
        match self {
            Self::Star(_) | Self::Seen(_) => "只更新标记，可撤销",
            Self::Trash(true) | Self::Junk(true) => "可在服务商清理前恢复，可能被定期清空",
            _ => "移动原邮件，可在服务商端移回",
        }
    }
}
impl LinkSettings {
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
    pub folder: String,
    pub validity: u32,
    pub uid: u32,
    pub before_trash: Option<String>,
}
impl Location {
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
    pub fn download_id(&self) -> String {
        let prefix = if self.folder.eq_ignore_ascii_case("INBOX") {
            "imap".into()
        } else {
            format!("sent-{}", self.folder)
        };
        format!("{prefix}-{}-{}", self.validity, self.uid)
    }
}

pub struct Pending {
    pub seq: i64,
    pub account: Account,
    pub mail_id: String,
    pub location: Location,
    pub operation: Operation,
    pub credential: String,
}
#[cfg(test)]
mod tests {
    use super::*;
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
