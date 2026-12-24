//! Stable host operations. Model access requires a separate registration and a scoped snapshot.
//! @author Andersen
/// 标明工具处理的内容留在本机还是会传给外部服务。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// 内容保留在本机。
    Device,
    /// 交由模型服务处理。
    Model,
    /// 同步到邮箱服务商。
    Provider,
}
/// 操作允许产生的副作用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// 仅查看现有内容。
    ReadOnly,
    /// 修改本机状态。
    LocalWrite,
    /// 变更服务器数据。
    RemoteWrite,
    /// 仅允许用户主动执行。
    HumanOnly,
    /// 当前宿主未提供此操作。
    Unsupported,
}

/// 由宿主静态声明的工具。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// 读取授权范围内的邮件。
    MailRead,
    /// 准备回复内容。
    Reply,
    /// 整理本机邮件状态。
    Organize,
    /// 调整邮件目录。
    Move,
    /// 将邮件归档。
    Archive,
    /// 访问邮件附件。
    Attachments,
    /// 将内容保存到本机文件。
    SaveFile,
    /// 管理待办事项。
    Tasks,
    /// 提供受控的读取能力。
    Read,
    /// 对邮件进行分析。
    Analyze,
    /// 同步服务商星标。
    ProviderStar,
    /// 同步服务商垃圾标记。
    ProviderJunk,
    /// 实际投递邮件。
    Send,
    /// 删除邮件记录。
    Delete,
    /// 永久清除内容。
    Purge,
    /// 修改本机星标。
    Star,
    /// 设置待办象限。
    Quadrant,
    /// 添加本地提醒。
    Reminder,
    /// 读取当前选中的邮件。
    CurrentMail,
}
/// 调用方必须匹配的工具接口版本。
pub const TOOL_VERSION: u16 = 1;
impl Tool {
    /// 宿主声明的可识别操作集。
    pub const ALL: [Self; 19] = [
        Self::MailRead,
        Self::Reply,
        Self::Organize,
        Self::Move,
        Self::Archive,
        Self::Attachments,
        Self::SaveFile,
        Self::Tasks,
        Self::Read,
        Self::Analyze,
        Self::ProviderStar,
        Self::ProviderJunk,
        Self::Send,
        Self::Delete,
        Self::Purge,
        Self::Star,
        Self::Quadrant,
        Self::Reminder,
        Self::CurrentMail,
    ];
    /// 描述工具标识、传输目标及副作用。
    pub const fn descriptor(self) -> (&'static str, u16, Destination, Effect) {
        use Destination::*;
        use Effect::*;
        use Tool::*;
        let (id, destination, effect) = match self {
            Star => ("mail.star", Device, LocalWrite),
            Quadrant => ("mail.quadrant", Device, LocalWrite),
            Reminder => ("reminder.create", Device, LocalWrite),
            CurrentMail => ("read_current_mail", Device, ReadOnly),
            MailRead => ("mail.read", Device, ReadOnly),
            Reply => ("draft.create", Device, LocalWrite),
            Organize => ("mail.organize", Device, LocalWrite),
            Move => ("mail.move", Device, LocalWrite),
            Archive => ("archive.create", Device, LocalWrite),
            Attachments => ("attachment.read", Device, ReadOnly),
            SaveFile => ("attachment.save", Device, LocalWrite),
            Tasks => ("task.create", Device, LocalWrite),
            Read => ("model.chat", Model, ReadOnly),
            Analyze => ("model.analyze", Model, ReadOnly),
            ProviderStar => ("provider.star", Provider, RemoteWrite),
            ProviderJunk => ("provider.junk", Provider, RemoteWrite),
            Send => ("mail.send", Provider, HumanOnly),
            Delete => ("mail.delete", Device, Unsupported),
            Purge => ("mail.purge", Provider, Unsupported),
        };

        (id, TOOL_VERSION, destination, effect)
    }
}
