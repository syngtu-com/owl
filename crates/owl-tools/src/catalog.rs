//! Stable host operations. Model access requires a separate registration and a scoped snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Device,
    Model,
    Provider,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    ReadOnly,
    LocalWrite,
    RemoteWrite,
    HumanOnly,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    MailRead,
    Reply,
    Organize,
    Move,
    Archive,
    Attachments,
    SaveFile,
    Tasks,
    Read,
    Analyze,
    ProviderStar,
    ProviderJunk,
    Send,
    Delete,
    Purge,
    Star,
    Quadrant,
    Reminder,
    CurrentMail,
}
pub const TOOL_VERSION: u16 = 1;
impl Tool {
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
