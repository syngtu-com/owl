//! 原生邮件工作台。主线程持有选择状态，SQLite 和网络结果按任务返回。
mod accounts;
mod storage;
mod sync;
mod view;
use crate::{
    model::{Account, File, Folder, Mail, Profiles},
    protocol,
    store::Store,
    theme::*,
};
use accounts::Page;
use chrono::Local;
use gpui_kit::{
    assets::IconName as G,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        *,
    },
    prelude::FluentBuilder,
    *,
};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use storage::StorageAction;
use tokio::runtime::Runtime;

actions!(
    owl,
    [Compose, SaveDraft, FindMail, Settings, AboutOwl, Quit]
);
pub fn menus(cx: &mut App) {
    use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-n"
            } else {
                "ctrl-n"
            },
            Compose,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            SaveDraft,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            FindMail,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            Settings,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-q"
            },
            Quit,
            None,
        ),
    ]);
    cx.set_menus(vec![
        Menu {
            disabled: false,
            name: "Owl".into(),
            items: vec![
                MenuItem::action("关于 Owl", AboutOwl),
                MenuItem::action("设置…", Settings),
                MenuItem::action("退出 Owl", Quit),
            ],
        },
        Menu {
            disabled: false,
            name: "邮件".into(),
            items: vec![
                MenuItem::action("写邮件", Compose),
                MenuItem::action("保存草稿", SaveDraft),
                MenuItem::action("搜索邮件", FindMail),
            ],
        },
        Menu {
            disabled: false,
            name: "编辑".into(),
            items: vec![
                MenuItem::action("撤销", Undo),
                MenuItem::action("重做", Redo),
                MenuItem::separator(),
                MenuItem::action("剪切", Cut),
                MenuItem::action("复制", Copy),
                MenuItem::action("粘贴", Paste),
                MenuItem::action("全选", SelectAll),
            ],
        },
    ]);
}

type Field = Entity<InputState>;
fn field(label: &str, value: &str, window: &mut Window, cx: &mut Context<Owl>) -> Field {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(label.to_string())
            .default_value(value.to_string())
    })
}
struct Editor {
    mail: Mail,
    sender: usize,
    to: Field,
    cc: Field,
    subject: Field,
    body: Entity<TextareaState>,
}
impl Editor {
    fn snapshot(&self, cx: &App) -> Mail {
        Mail {
            to: self.to.read(cx).value().trim().into(),
            cc: self.cc.read(cx).value().trim().into(),
            subject: self.subject.read(cx).value().to_string(),
            body: self.body.read(cx).value().to_string(),
            time: Local::now().timestamp(),
            ..self.mail.clone()
        }
    }
}
struct Login {
    index: Option<usize>,
    email: Field,
    password: Field,
    imap: Field,
    smtp: Field,
}
#[derive(Clone, Copy)]
enum Action {
    Sidebar,
    Folder(Folder),
    Select(usize),
    Sort,
    Move(isize),
    Star,
    Mark,
    Trash,
    Archive,
    Copy,
    New,
    Edit,
    Reply,
    Forward,
    Close,
    Save,
    Send,
    Attach,
    Remove(usize),
    Download(usize),
    Settings,
    Storage(StorageAction),
    Sync,
    CancelSync,
    Connect,
    About,
    Configure(Option<usize>),
    SaveAccount,
    Switch(usize),
    Filter(usize),
    All,
    Toggle(usize),
    Sender(usize),
    ClearSecret(usize),
    ConfirmRemoval(usize),
    Forget(usize),
    Find,
    Quit,
}
pub struct Owl {
    db: Store,
    runtime: Arc<Runtime>,
    profiles: Profiles,
    reports: HashMap<Account, Result<String, String>>,
    jobs: HashMap<Account, Arc<AtomicBool>>,
    mails: Vec<Mail>,
    folder: Folder,
    selected: Option<usize>,
    ascending: bool,
    collapsed: bool,
    picker_open: bool,
    editor: Option<Editor>,
    page: Option<Page>,
    usage: Option<crate::store::storage::Usage>,
    search: Field,
    query: String,
    focus: FocusHandle,
    status: String,
    busy: bool,
    cancel_sync: Option<Arc<AtomicBool>>,
    list_scroll: ScrollHandle,
}
impl Owl {
    pub fn new(
        (db, profiles, mails): (Store, Profiles, Vec<Mail>),
        runtime: Arc<Runtime>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = field("搜索当前文件夹…", "", w, cx);
        cx.subscribe(&search, |this, state, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.query = state.read(cx).value().trim().to_lowercase();
                this.first();
                cx.notify()
            }
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let entity = cx.entity().downgrade();
        w.on_window_should_close(cx, move |_, cx| {
            entity
                .update(cx, |this, cx| this.close_window(cx))
                .unwrap_or(true)
        });
        cx.on_app_quit(|this, cx| {
            this.close_window(cx);
            async {}
        })
        .detach();
        let mut this = Self {
            db,
            runtime,
            profiles,
            jobs: HashMap::new(),
            reports: HashMap::new(),
            mails,
            folder: Folder::Inbox,
            selected: None,
            ascending: false,
            collapsed: false,
            picker_open: false,
            editor: None,
            page: None,
            usage: None,
            search,
            query: String::new(),
            focus,
            status: String::new(),
            busy: false,
            cancel_sync: None,
            list_scroll: ScrollHandle::new(),
        };
        this.first();
        this.status = this.mailbox_status();
        Self::schedule(cx);
        this
    }
    fn visible(&self) -> Vec<usize> {
        let mut ids: Vec<_> = self
            .mails
            .iter()
            .enumerate()
            .filter(|(_, m)| self.folder.matches(m) && m.contains(&self.query))
            .map(|(i, _)| i)
            .collect();
        ids.sort_by_key(|i| std::cmp::Reverse(self.mails[*i].time));
        if self.ascending {
            ids.reverse()
        }
        ids
    }
    fn first(&mut self) {
        self.selected = self.visible().first().copied();
        self.list_scroll.set_offset(point(px(0.), px(0.)));
    }
    fn close_window(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            self.status = "请等待当前任务结束后再退出".into();
            cx.notify();
            return false;
        }
        self.cancel_all();
        if let Some(e) = &self.editor {
            let Some(sender) = self.profiles.sender(e.sender) else {
                return false;
            };
            let mail = e.snapshot(cx);
            let has_content = !mail.body.is_empty()
                || !mail.to.is_empty()
                || !mail.cc.is_empty()
                || !mail.subject.is_empty()
                || !mail.files.is_empty();
            if has_content
                && !matches!(
                    self.db.save_draft(sender, &mail).blocking_recv(),
                    Ok(Ok(()))
                )
            {
                self.status = "保存草稿失败，请检查磁盘空间".into();
                cx.notify();
                return false;
            }
        }
        if self.db.flush().is_err() {
            return false;
        }
        self.editor = None;
        true
    }
    fn start_edit(&mut self, mail: Mail, w: &mut Window, cx: &mut Context<Self>) {
        let to = field("多个地址用英文逗号分隔", &mail.to, w, cx);
        let cc = field("可选", &mail.cc, w, cx);
        let subject = field("邮件主题", &mail.subject, w, cx);
        let body = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("撰写邮件…")
                .default_value(mail.body.clone())
        });
        if mail.to.is_empty() {
            to.update(cx, |s, cx| s.focus(w, cx))
        } else {
            body.update(cx, |s, cx| s.focus(w, cx))
        }
        self.status = if self.profiles.current().demo() {
            "本地示例 · 不会对外发信"
        } else {
            "发送前自动保存草稿"
        }
        .into();
        let Some(sender) = self
            .profiles
            .accounts
            .iter()
            .position(|a| a.key() == mail.owner)
        else {
            self.status = "邮件所属邮箱不存在".into();
            return;
        };
        self.editor = Some(Editor {
            sender,
            mail,
            to,
            cc,
            subject,
            body,
        });
    }
    fn save(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let Some(sender) = self.profiles.sender(editor.sender) else {
            self.status = "请重新选择已启用的发件邮箱".into();
            return;
        };
        let mut m = editor.snapshot(cx);
        let account = sender.clone();
        let credential = self.profiles.vault.get(&account.key()).cloned();
        let store = self.db.clone();
        let rt = self.runtime.clone();
        let origin = m.owner.clone();
        self.busy = true;
        self.status = if send {
            "正在发送…"
        } else {
            "正在保存…"
        }
        .into();
        cx.spawn(async move |this, cx| {
            let mut delivered = false;
            let mut saved = false;
            let result: Result<()> = async {
                store.save_draft(&account, &m).await??;
                m.owner = account.key();
                saved = true;
                if send {
                    for file in &mut m.files {
                        if file.bytes.is_none() {
                            file.bytes = Some(Arc::new(store.data(file.clone()).await??))
                        }
                    }
                    let outgoing = m.clone();
                    let a = account.clone();
                    rt.spawn_blocking(move || {
                        let password = if a.demo() {
                            String::new()
                        } else {
                            crate::vault::load(
                                &a,
                                &credential.ok_or_else(|| {
                                    anyhow::anyhow!("请在邮箱管理中为 {} 保存授权码", a.email)
                                })?,
                            )?
                        };
                        protocol::send(&a, &password, &outgoing)
                    })
                    .await??;
                    delivered = true;
                    m.folder = Folder::Sent;
                    store.put(&account, &m).await??;
                }
                Ok(())
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if saved {
                    for file in &mut m.files {
                        file.bytes = None
                    }
                    this.mails
                        .retain(|old| old.owner != origin || old.id != m.id);
                    let visible = this.profiles.includes(&account);
                    let folder = m.folder;
                    if visible {
                        this.mails.insert(0, m)
                    }
                    if let Some(editor) = &mut this.editor {
                        editor.mail.owner = account.key();
                    }
                    this.first();
                    if result.is_ok() || delivered {
                        this.editor = None;
                        if visible {
                            this.folder = folder;
                            this.selected = Some(0);
                            this.ascending = false;
                        }
                    }
                }
                this.status = match result {
                    Err(_) if delivered => "邮件已投递，但本地记录写入失败，请勿重发".into(),
                    Err(e) if saved => format!("已保留草稿 · {e:#}"),
                    Err(e) => format!("草稿保存失败 · {e:#}"),
                    Ok(()) if !send => format!("草稿已保存到 {}", account.address()),
                    Ok(()) if account.demo() => "模拟发送完成 · 未对外发信".into(),
                    Ok(()) => format!("已通过 {} 发送", account.email),
                };
                cx.notify()
            });
        })
        .detach();
    }
    fn attach(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let used: usize = editor.mail.files.iter().map(|f| f.len).sum();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("添加附件".into()),
        });
        let rt = self.runtime.clone();
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let result: Result<_> = async {
                let Some(paths) = rx.await?? else {
                    return Ok(vec![]);
                };
                rt.spawn_blocking(move || {
                    use std::io::Read;
                    let mut remaining = protocol::MAX_BYTES.saturating_sub(used);
                    let mut files = vec![];
                    for path in paths {
                        let mut bytes = vec![];
                        std::fs::File::open(&path)?
                            .take(remaining as u64 + 1)
                            .read_to_end(&mut bytes)?;
                        anyhow::ensure!(bytes.len() <= remaining, "附件总大小不能超过 16 MiB");
                        remaining -= bytes.len();
                        files.push(File::new(
                            &path.file_name().unwrap_or_default().to_string_lossy(),
                            bytes,
                        ));
                    }
                    Ok(files)
                })
                .await?
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(files) => {
                        if let Some(e) = &mut this.editor {
                            e.mail.files.extend(files)
                        }
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn download(&mut self, file: File, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_new_path(
            &dirs::download_dir().unwrap_or_else(std::env::temp_dir),
            Some(&file.name),
        );
        let db = self.db.clone();
        let rt = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result: Result<_> = async {
                let Some(path) = rx.await?? else {
                    return Ok("已取消保存");
                };
                let bytes = db.data(file).await??;
                rt.spawn_blocking(move || std::fs::write(path, bytes))
                    .await??;
                Ok("附件已保存")
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.status = result
                    .map(String::from)
                    .unwrap_or_else(|e| format!("保存失败 · {e}"));
                cx.notify()
            });
        })
        .detach();
    }
    fn persist(&self, index: usize, cx: &mut Context<Self>) {
        let Some(account) = self.profiles.owner(&self.mails[index]) else {
            return;
        };
        let rx = self.db.put(account, &self.mails[index]);
        cx.spawn(async move |this, cx| {
            if !matches!(rx.await, Ok(Ok(()))) {
                let _ = this.update(cx, |this, cx| {
                    this.status = "本地更改未保存，请检查磁盘空间".into();
                    cx.notify()
                });
            }
        })
        .detach();
    }
    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = Some(i);
        if self.mails[i].unread && self.folder != Folder::Unread {
            self.mails[i].unread = false;
            self.persist(i, cx)
        }
    }
    fn act(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use self::Action::*;
        if matches!(action, CancelSync) {
            self.cancel_all();
            self.status = "已取消后台同步".into();
            cx.notify();
            if let Some(flag) = self.cancel_sync.take() {
                flag.store(true, Ordering::Relaxed);
                self.busy = false;
                self.status = "已取消同步".into();
                cx.notify()
            }
            return;
        }
        if self.busy {
            return;
        }
        if !matches!(action, Filter(_)) {
            self.picker_open = false;
        }
        if matches!(action, Quit) {
            if self.close_window(cx) {
                cx.quit()
            }
            return;
        }
        if self.editor.is_some()
            && !matches!(action, Attach | Remove(_) | Send | Save | Close | Sender(_))
        {
            self.status = "请先保存或关闭正在编辑的邮件".into();
            cx.notify();
            return;
        }
        if self.page.is_some()
            && !matches!(
                action,
                Settings
                    | Storage(_)
                    | About
                    | Close
                    | Configure(_)
                    | Connect
                    | SaveAccount
                    | Switch(_)
                    | All
                    | Toggle(_)
                    | ClearSecret(_)
                    | ConfirmRemoval(_)
                    | Forget(_)
            )
        {
            return;
        }
        if matches!(
            action,
            Folder(_)
                | New
                | Edit
                | Forward
                | Reply
                | Toggle(_)
                | ClearSecret(_)
                | Connect
                | SaveAccount
                | Forget(_)
        ) {
            self.query.clear();
            self.search.update(cx, |s, cx| s.set_value("", w, cx));
        }
        match action {
            Sidebar => self.collapsed = !self.collapsed,
            Folder(f) => {
                self.folder = f;
                self.first()
            }
            Sort => {
                self.ascending = !self.ascending;
                self.first()
            }
            Find => self.search.update(cx, |s, cx| s.focus(w, cx)),
            Select(i) => {
                self.focus.focus(w, cx);
                self.select(i, cx)
            }
            Move(delta) => {
                let ids = self.visible();
                if let Some(pos) = ids.iter().position(|i| Some(*i) == self.selected) {
                    let next = pos.saturating_add_signed(delta);
                    if let Some(i) = ids.get(next) {
                        self.select(*i, cx);
                        self.list_scroll.scroll_to_item(next)
                    }
                }
            }
            New => self.start_edit(Mail::draft(self.profiles.current()), w, cx),
            Close => {
                self.editor = None;
                self.page = None;
                self.focus.focus(w, cx);
                self.status = self.mailbox_status()
            }
            Sender(i) => {
                if let (Some(editor), Some(account)) = (&mut self.editor, self.profiles.sender(i)) {
                    editor.sender = i;
                    editor.mail.from = account.address().into();
                    self.status = format!("发件邮箱 · {}", account.address());
                }
            }
            Save | Send => self.save(matches!(action, Send), cx),
            Attach => self.attach(cx),
            Remove(i) => {
                if let Some(e) = &mut self.editor {
                    e.mail.files.remove(i);
                }
            }
            Storage(op) => self.storage_action(op, w, cx),
            Settings | About | Configure(_) | Connect | SaveAccount | Sync | Switch(_)
            | Filter(_) | All | Toggle(_) | ClearSecret(_) | ConfirmRemoval(_) | Forget(_) => {
                if let Err(e) = self.account_action(action, w, cx) {
                    self.status = e.to_string()
                }
            }
            _ => {
                let Some(i) = self.selected else { return };
                let m = &self.mails[i];
                match action {
                    Download(idx) => self.download(m.files[idx].clone(), cx),
                    Copy => {
                        cx.write_to_clipboard(ClipboardItem::new_string(m.body.clone()));
                        self.status = "正文已复制".into()
                    }
                    Reply | Forward => {
                        if let Some(a) = self.profiles.owner(m) {
                            self.start_edit(m.response(a, matches!(action, Forward)), w, cx);
                        }
                    }
                    Edit => self.start_edit(m.clone(), w, cx),
                    _ => {
                        let m = &mut self.mails[i];
                        match action {
                            Star => m.starred = !m.starred,
                            Mark => m.unread = !m.unread,
                            Archive => {
                                m.folder = if m.folder == crate::model::Folder::Archive {
                                    crate::model::Folder::Inbox
                                } else {
                                    crate::model::Folder::Archive
                                }
                            }
                            Trash => m.trash_or_restore(),
                            _ => return,
                        }
                        self.persist(i, cx);
                        if !self.folder.matches(&self.mails[i]) {
                            self.first()
                        }
                    }
                }
            }
        }
        cx.notify()
    }
}
