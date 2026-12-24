//! 原生邮件工作台。主线程持有选择状态，SQLite 和网络结果按任务返回。
mod accounts;
mod rich;
use crate::store::diagnostics::Event as LogEvent;
mod assistant;
mod control;
mod credentials;
mod document;
mod guard;
mod link;
mod logs;
use assistant::{Assistant, Op};
use guard::GuardAction;
use logs::LogAction;
mod permissions;
mod sessions;
mod storage;
mod sync;
mod todos;
mod view;
mod window;
mod workflows;
use crate::{
    model::{self, Account, File, Folder, Mail, Profiles},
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
        input::{Input, InputEvent, InputState},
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
use todos::{Planner, TaskAction as T};
use tokio::runtime::Runtime;

actions!(
    owl,
    [Compose, SaveDraft, FindMail, Settings, AboutOwl, Quit]
);
pub fn menus(name: &'static str, cx: &mut App) {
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
    let mac = cfg!(target_os = "macos");
    let writer = Some("OwlWriter");
    cx.bind_keys([
        KeyBinding::new(if mac { "cmd-v" } else { "ctrl-v" }, Paste, writer),
        KeyBinding::new(if mac { "cmd-c" } else { "ctrl-c" }, Copy, writer),
        KeyBinding::new(if mac { "cmd-x" } else { "ctrl-x" }, Cut, writer),
        KeyBinding::new(if mac { "cmd-a" } else { "ctrl-a" }, SelectAll, writer),
        KeyBinding::new(if mac { "cmd-z" } else { "ctrl-z" }, Undo, writer),
        KeyBinding::new(if mac { "cmd-shift-z" } else { "ctrl-y" }, Redo, writer),
    ]);
    cx.set_menus(vec![
        Menu {
            disabled: false,
            name: name.into(),
            items: vec![
                MenuItem::action(format!("关于 {name}"), AboutOwl),
                MenuItem::action("设置…", Settings),
                MenuItem::action(format!("退出 {name}"), Quit),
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
    translation: Option<view::DraftTranslation>,
    mail: Mail,
    sender: usize,
    to: Field,
    show_cc: bool,
    more_format: bool,
    cc: Field,
    subject: Field,
    rich: rich::Rich,
}
impl Editor {
    fn snapshot(&self, cx: &App) -> Mail {
        let mut m = Mail {
            to: self.to.read(cx).value().trim().into(),
            cc: self.cc.read(cx).value().trim().into(),
            subject: self.subject.read(cx).value().to_string(),

            time: Local::now().timestamp(),
            ..self.mail.clone()
        };
        self.rich.write(&mut m, cx);
        m
    }
}
struct OAuthForm {
    provider: owl_app::oauth::Provider,
    id: Field,
    secret: Field,
    password_mode: bool,
    options: bool,
    waiting: Option<Arc<AtomicBool>>,
    error: String,
}
impl Drop for OAuthForm {
    fn drop(&mut self) {
        if let Some(stop) = &self.waiting {
            stop.store(true, Ordering::Relaxed);
        }
    }
}
struct Login {
    custom_icon: model::MailIcon,
    oauth: Option<OAuthForm>,
    provider: Option<model::MailProvider>,
    server_drafts: HashMap<&'static str, (String, String)>,
    advanced: bool,
    index: Option<usize>,
    email: Field,
    password: Field,
    imap: Field,
    smtp: Field,
}
#[derive(Clone, Copy)]
enum Action {
    Sidebar,
    Output(view::OutputOp),
    Ai(Op),
    Task(T),
    Spam,
    Folder(Folder),
    Select(usize),
    Multi,
    Check(usize),
    Sort,
    FilterDrafts,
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
    ResumeSettings,
    Storage(StorageAction),
    Credentials(credentials::Operation),
    Logs(LogAction),
    Guard(GuardAction),
    Sync,
    CancelSync,
    Connect,
    About,
    Extension(usize),
    Configure(Option<usize>),
    ChooseProvider(model::MailProvider),
    SetMailIcon(model::MailIcon),
    Authorize,
    CancelLogin,
    OAuthOptions,
    LoginMethod,
    ServerOptions,
    Link(link::LinkAction),
    SaveAccount,
    Switch(usize),
    Filter(usize),
    All,
    Toggle(usize),
    Sender(usize),
    ShowCc,
    MoreFormat,
    ClearSecret(usize),
    ConfirmRemoval(usize),
    Forget(usize),
    Find,
    Quit,
}
pub struct Owl {
    extensions: Vec<crate::SettingsEntry>,
    product: owl_app::Product,
    assistant: owl_app::assistant::AssistantService,
    ai: Assistant,
    planner: Planner,
    outputs: view::Outputs,
    db: Store,
    runtime: Arc<Runtime>,
    profiles: Profiles,
    reports: HashMap<Account, Result<String, String>>,
    jobs: HashMap<Account, Arc<AtomicBool>>,
    content_preview: Option<view::Preview>,
    layout_cache: std::cell::RefCell<protocol::LayoutCache>,
    picture_cache: view::content_preview::PictureCache,
    prefer_plain: bool,
    reading_zoom: i8,
    content_book: Option<crate::store::content::Book>,
    mails: Vec<Mail>,
    folder: Folder,
    selected: Option<usize>,
    checked: Option<Vec<crate::store::chats::MailRef>>,
    ascending: bool,
    review_drafts: bool,
    layout: crate::store::layout::MainLayout,
    layout_save: Option<gpui_kit::Task<()>>,
    picker_open: bool,
    editor: Option<Editor>,
    page: Option<Page>,
    settings_route: Option<(Action, Option<Action>)>,
    usage: Option<crate::store::storage::Usage>,
    storage_tab: storage::Tab,
    maintenance: crate::store::storage::Policy,
    search: Field,
    query: String,
    writers: HashMap<Account, link::Writer>,
    link_errors: HashMap<Account, String>,
    main_window: AnyWindowHandle,
    focus: FocusHandle,
    status: String,
    busy: bool,
    risk_writes: guard::ReviewWrites,
    cancel_sync: Option<Arc<AtomicBool>>,
    list_scroll: VirtualListScrollHandle,
    list_drag: Option<(Pixels, f32, Option<f32>)>,
}
// 已读邮件只在它仍是当前阅读对象时保留这一行，真实未读统计和四象限仍按 Folder::matches。
fn list_matches(folder: Folder, mail: &Mail, current: bool) -> bool {
    folder.matches(mail)
        || (folder == Folder::Unread
            && current
            && !matches!(mail.folder, Folder::Trash | Folder::Spam))
}
impl Owl {
    pub fn new(
        app: owl_app::Application,
        extensions: Vec<crate::SettingsEntry>,
        layout: crate::store::layout::MainLayout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let owl_app::Application {
            product,
            db,
            profiles,
            mails,
            runtime,
            assistant,
        } = app;
        let search = field("搜索邮件、报告或待办…", "", w, cx);
        cx.subscribe(&search, |this, state, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                let next = state.read(cx).value().trim().to_lowercase();
                if this.query == next {
                    return;
                }
                this.query = next;
                if this.outputs.library {
                    this.outputs.search_changed();
                } else {
                    this.first();
                }
                cx.notify()
            }
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let entity = cx.entity().downgrade();
        w.on_window_should_close(cx, move |w, cx| {
            entity
                .update(cx, |this, cx| {
                    this.capture_main_window(w, cx);
                    this.close_window(cx)
                })
                .unwrap_or(true)
        });
        cx.on_app_quit(|this, cx| {
            this.close_window(cx);
            async {}
        })
        .detach();
        let planner = db.planner().blocking_recv().ok().and_then(|r| r.ok());
        let planner_failed = planner.is_none();
        let ai = Assistant::load(&db);
        let content_book = db.content_book().blocking_recv().ok().and_then(Result::ok);
        let load_failed = ai.is_err();
        let mut this = Self {
            extensions,
            product,
            assistant,
            ai: ai.unwrap_or_default(),
            outputs: Default::default(),
            planner: Planner {
                data: planner.unwrap_or_default(),
                ..Default::default()
            },
            db,
            runtime,
            profiles,
            jobs: HashMap::new(),
            content_preview: None,
            layout_cache: Default::default(),
            picture_cache: Default::default(),
            prefer_plain: false,
            reading_zoom: 0,
            content_book,
            reports: HashMap::new(),
            mails,
            folder: Folder::Inbox,
            selected: None,
            checked: None,
            ascending: false,
            review_drafts: false,
            layout,
            layout_save: None,
            picker_open: false,
            editor: None,
            page: None,
            settings_route: None,
            usage: None,
            storage_tab: Default::default(),
            maintenance: Default::default(),
            search,
            query: String::new(),
            writers: HashMap::new(),
            link_errors: HashMap::new(),
            main_window: w.window_handle(),
            focus,
            status: String::new(),
            busy: false,
            risk_writes: Default::default(),
            cancel_sync: None,
            list_scroll: VirtualListScrollHandle::new(),
            list_drag: None,
        };
        this.track_main_window(w, cx);
        this.first();
        this.status = if planner_failed {
            "待办数据读取失败，请检查本地数据库".into()
        } else if load_failed {
            "本地 AI 配置不可用，已停用助手".into()
        } else {
            this.mailbox_status()
        };
        if planner_failed {
            this.db.note(LogEvent::Planner);
        }
        if load_failed {
            this.db.note(LogEvent::Preferences);
        }
        if !planner_failed && !load_failed {
            this.resume_scans(cx);
            Self::schedule_reports(cx);
        }
        Self::schedule_maintenance(cx);
        Self::schedule(cx);
        Self::start_reminders(cx);
        this
    }
    fn visible(&self) -> Vec<usize> {
        let mut ids: Vec<_> = self
            .mails
            .iter()
            .enumerate()
            .filter(|(i, m)| {
                list_matches(
                    self.folder,
                    m,
                    !self.planner.mail_board && self.selected == Some(*i),
                ) && (!self.review_drafts
                    || self.folder != Folder::Drafts
                    || m.awaiting_confirmation)
                    && m.contains(&self.query)
            })
            .map(|(i, _)| i)
            .collect();
        ids.sort_by_key(|i| std::cmp::Reverse(self.mails[*i].time));
        if self.ascending {
            ids.reverse()
        }
        ids
    }
    fn first(&mut self) {
        self.checked = None;
        // 智能未读箱只在明确打开邮件后标记。切换邮箱、筛选、排序不代替用户阅读。
        self.selected = if self.folder == Folder::Unread {
            None
        } else {
            self.visible().first().copied()
        };
        self.list_scroll.set_offset(point(px(0.), px(0.)));
    }
    fn close_window(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy || !self.risk_writes.is_empty() {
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
                self.db.note(LogEvent::Draft);
                self.status = "保存草稿失败，请检查磁盘空间".into();
                cx.notify();
                return false;
            }
        }
        // 退出时即使仍在拖动或延迟计时，也在工作队列刷新前写入最终位置。
        self.layout_save = None;
        drop(self.db.save_preference("main_layout", self.layout.clone()));
        self.dismiss_assistant(cx);
        if self.db.flush().is_err() {
            return false;
        }
        self.editor = None;
        true
    }
    fn start_edit(&mut self, mut mail: Mail, w: &mut Window, cx: &mut Context<Self>) {
        let to = field("多个地址用英文逗号分隔", &mail.to, w, cx);
        let cc = field("可选", &mail.cc, w, cx);
        let subject = field("邮件主题", &mail.subject, w, cx);
        let rich = rich::Rich::open(&mut mail, w, cx);
        let pending = rich
            .images
            .iter()
            .enumerate()
            .filter(|(_, f)| f.bytes.is_none())
            .map(|(i, f)| (i, self.db.data(f.clone())))
            .collect::<Vec<_>>();
        if !pending.is_empty() {
            let body = rich.focus.clone();
            cx.spawn(async move |this, cx| {
                for (i, rx) in pending {
                    if let Ok(Ok(bytes)) = rx.await
                        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(e) = this.editor.as_mut().filter(|e| e.rich.focus == body) {
                                e.rich.pictures.push((
                                    i,
                                    Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                                ));
                                cx.notify();
                            }
                        });
                    }
                }
            })
            .detach();
        }
        if mail.to.is_empty() {
            to.update(cx, |s, cx| s.focus(w, cx))
        } else {
            rich.focus.focus(w, cx)
        }
        let Some(sender) = self
            .profiles
            .accounts
            .iter()
            .position(|a| a.key() == mail.owner)
        else {
            self.status = "邮件所属邮箱不存在".into();
            return;
        };
        self.status = if protocol::simulated(&self.profiles.accounts[sender]) {
            "模拟发送 · 只保存到本机已发送，不对外投递"
        } else {
            "发送前自动保存草稿"
        }
        .into();
        self.editor = Some(Editor {
            translation: None,
            show_cc: !mail.cc.is_empty(),
            more_format: false,
            sender,
            mail,
            to,
            cc,
            subject,
            rich,
        });
    }
    fn save(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        if editor.rich.panel.is_some() {
            self.status = "请先完成编辑或关闭正文工具面板".into();
            cx.notify();
            return;
        }
        let Some(sender) = self.profiles.sender(editor.sender) else {
            self.status = "请重新选择已启用的发件邮箱".into();
            return;
        };
        let m = editor.snapshot(cx);
        if send && m.files.iter().map(|f| f.len).sum::<usize>() > protocol::MAX_BYTES {
            self.status = "附件合计超过 16 MiB，请减少附件或取消附带源码".into();
            cx.notify();
            return;
        }
        let account = sender.clone();
        if send {
            owl_app::retry_mail();
        }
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
            let owl_app::mail::Delivery {
                saved,
                delivered,
                result,
                message: m,
            } = owl_app::mail::save(store, rt, account.clone(), credential, m, send).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if saved {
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
                            this.planner.mail_board = false;
                            this.folder = folder;
                            this.selected = Some(0);
                            this.ascending = false;
                        }
                    }
                }
                if let Err(e) = &result {
                    let event = if delivered {
                        LogEvent::SentCopy
                    } else if saved {
                        LogEvent::Delivery
                    } else {
                        LogEvent::Draft
                    };
                    this.db.log_event(
                        event,
                        Some(e),
                        this.profiles.accounts.iter().position(|a| a == &account),
                    );
                }
                this.status = match result {
                    Err(_) if delivered => "邮件已投递，但本地记录写入失败，请勿重发".into(),
                    Err(e) if saved => format!("已保留草稿 · {e:#}"),
                    Err(e) => format!("草稿保存失败 · {e:#}"),
                    Ok(()) if !send => format!("草稿已保存到 {}", account.address()),
                    Ok(()) if protocol::simulated(&account) => "模拟发送完成 · 未对外发信".into(),
                    Ok(()) => format!("已通过 {} 发送", account.email),
                };
                cx.notify()
            });
        })
        .detach();
    }
    fn attach(&mut self, inline: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.add_paths(inline, None, w, cx);
    }
    fn add_paths(
        &mut self,
        inline: bool,
        paths: Option<Vec<std::path::PathBuf>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_files(inline, paths, None, w, cx);
    }
    fn paste_picture(&mut self, bytes: Vec<u8>, w: &mut Window, cx: &mut Context<Self>) {
        self.load_files(true, None, Some(bytes), w, cx);
    }
    fn load_files(
        &mut self,
        inline: bool,
        paths: Option<Vec<std::path::PathBuf>>,
        paste: Option<Vec<u8>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &self.editor else { return };
        let current = editor.snapshot(cx);
        let mut available =
            12usize.saturating_sub(editor.rich.image_count(&current, editor.mail.files.len()));
        let used: usize = current.files.iter().map(|f| f.len).sum();
        let rx = (paths.is_none() && paste.is_none()).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some(
                    if inline {
                        "插入图片"
                    } else {
                        "添加附件"
                    }
                    .into(),
                ),
            })
        });
        let rt = self.runtime.clone();
        self.busy = true;
        cx.spawn_in(w, async move |this, cx| {
            let result: Result<_> = async {
                let paths = if let Some(rx) = rx { rx.await?? } else { paths }.unwrap_or_default();
                rt.spawn_blocking(move || {
                    use std::io::Read;
                    let mut remaining = protocol::MAX_BYTES.saturating_sub(used);
                    let mut files = vec![];
                    let sources = paths
                        .into_iter()
                        .map(|path| (path, None))
                        .chain(paste.map(|b| (std::path::PathBuf::from("剪贴板.png"), Some(b))));
                    for (path, data) in sources {
                        let bytes = if let Some(bytes) = data {
                            bytes
                        } else {
                            let mut bytes = vec![];
                            anyhow::ensure!(path.is_file(), "请选择普通文件");

                            std::fs::File::open(&path)?
                                .take(remaining as u64 + 1)
                                .read_to_end(&mut bytes)?;
                            bytes
                        };
                        anyhow::ensure!(bytes.len() <= remaining, "附件总大小不能超过 16 MiB");
                        if inline {
                            anyhow::ensure!(available > 0, "每封邮件最多内嵌 12 张图片");
                            available -= 1;
                            let bytes = owl_app::mail::inline_png(&bytes).map_err(|_| {
                                anyhow::anyhow!("请选择 4 MiB 以内的 PNG、JPEG、WebP 或 GIF 图片")
                            })?;
                            anyhow::ensure!(bytes.len() <= remaining, "附件总大小不能超过 16 MiB");
                            remaining -= bytes.len();
                            let name = path.file_stem().unwrap_or_default().to_string_lossy();
                            files.push(File::new(&format!("{name}.png"), bytes));
                            continue;
                        }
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
            let _ = this.update_in(cx, |this, w, cx| {
                this.busy = false;
                match result {
                    Ok(files) => {
                        if let Some(e) = &mut this.editor {
                            if inline {
                                for f in files {
                                    e.rich.image(f, w, cx);
                                }
                            } else {
                                e.mail.files.extend(files)
                            }
                        }
                    }
                    Err(e) => {
                        this.db.error(LogEvent::AddFile, &e);
                        this.status = e.to_string()
                    }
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
                if let Err(e) = &result {
                    this.db.error(LogEvent::SaveFile, e);
                }
                this.status = result
                    .map(String::from)
                    .unwrap_or_else(|e| format!("保存失败 · {e}"));
                cx.notify()
            });
        })
        .detach();
    }
    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = Some(i);
        if let Some(op) = link::mark_opened(&mut self.mails[i]) {
            self.persist_action(i, op, cx);
        }
    }
    fn act(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use self::Action::*;
        if self.route_window_action(action, w, cx) {
            return;
        }
        if matches!(action, ResumeSettings) {
            if self.page.is_some()
                || self.editor.is_some()
                || self.busy
                || self.planner.form.is_some()
            {
                return;
            }
            let (page, tab) = self.settings_route.unwrap_or((Settings, None));
            self.act(page, w, cx);
            if self.page.is_some()
                && let Some(tab) = tab
            {
                self.act(tab, w, cx)
            }
            return;
        }
        if matches!(action, CancelLogin) {
            if let Some(Page::Edit(f)) = &mut self.page
                && let Some(o) = &mut f.oauth
                && let Some(stop) = o.waiting.take()
            {
                stop.store(true, Ordering::Relaxed);
                self.busy = false;
                self.status = "已取消授权登录".into();
                cx.notify();
            }
            return;
        }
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
        if matches!(self.page, Some(Page::Storage(None)))
            && self
                .usage
                .as_ref()
                .is_some_and(|u| u.policy != self.maintenance)
            && matches!(
                action,
                Settings
                    | About
                    | Extension(_)
                    | Credentials(_)
                    | Logs(_)
                    | Guard(_)
                    | Close
                    | Ai(Op::Retention)
                    | Storage(StorageAction::Show | StorageAction::Tab(_))
                    | Ai(Op::Settings
                        | Op::Automation
                        | Op::Protection
                        | Op::PermissionsPage
                        | Op::AuditPage)
            )
        {
            self.status = "自动清理有未保存的更改，请先保存或撤销".into();
            cx.notify();
            return;
        }
        if let Some(Page::Ai(f)) = &self.page
            && f.edited(&self.ai.settings, cx)
            && matches!(
                action,
                Settings
                    | About
                    | Extension(_)
                    | Credentials(_)
                    | Storage(_)
                    | Logs(_)
                    | Guard(_)
                    | Close
                    | Ai(Op::Settings
                        | Op::Automation
                        | Op::Protection
                        | Op::Tab(_)
                        | Op::PermissionsPage
                        | Op::AuditPage)
            )
        {
            self.status = "有未保存的更改，请先保存或撤销".into();
            cx.notify();
            return;
        }
        if let Some(Page::Automation(f)) = &self.page
            && f.changed(&self.ai.settings, cx)
            && matches!(
                action,
                Settings
                    | About
                    | Extension(_)
                    | Credentials(_)
                    | Storage(_)
                    | Logs(_)
                    | Guard(_)
                    | Close
                    | Ai(Op::Settings
                        | Op::PermissionsPage
                        | Op::AuditPage
                        | Op::Protection
                        | Op::Automation
                        | Op::ReportSettings
                        | Op::ReviewDrafts
                        | Op::Backfill)
            )
        {
            self.status = "请先保存设置或撤销更改".into();
            cx.notify();
            return;
        }
        // 在模型、权限和自动化之间切换时保留助手的会话和已选邮件。
        if matches!(
            action,
            Settings | About | Extension(_) | Credentials(_) | Storage(_) | Logs(_) | Guard(_)
        ) && let Some(id) = self.ai.resume.take()
        {
            self.ai.release_session(id);
        }
        if self.ai.testing
            && matches!(
                action,
                Settings
                    | About
                    | Extension(_)
                    | Credentials(_)
                    | Storage(_)
                    | Logs(_)
                    | Guard(_)
                    | Close
            )
        {
            self.ai.cancel_test();
        }
        if !matches!(action, Filter(_)) {
            self.picker_open = false;
        }
        if matches!(action, Quit) {
            self.capture_main_window(w, cx);
            if self.close_window(cx) {
                cx.quit()
            }
            return;
        }
        if self.planner.form.is_some() && !matches!(action, Task(_)) {
            return;
        }
        if self.editor.is_some()
            && !matches!(
                action,
                Attach
                    | Remove(_)
                    | Send
                    | Save
                    | Close
                    | Sender(_)
                    | ShowCc
                    | MoreFormat
                    | Ai(Op::Stop
                        | Op::Open
                        | Op::Detach
                        | Op::Dock
                        | Op::Hide
                        | Op::Panel(_)
                        | Op::Shortcuts
                        | Op::History(_)
                        | Op::OnDemand
                        | Op::Copy(_)
                        | Op::Ask(_)
                        | Op::AnswerChat(_, _, _)
                        | Op::AllowSession(_)
                        | Op::RevokeSession
                        | Op::AnswerStep(_, _)
                        | Op::HistoryPreview(_)
                        | Op::HistoryStart
                        | Op::HistoryCancel
                        | Op::Report(_)
                        | Op::Switch(_))
                    | Task(
                        T::Import(_)
                            | T::Choose(_)
                            | T::EditProposal(_, _)
                            | T::Save
                            | T::Cancel
                            | T::Time(_)
                            | T::Remind
                            | T::Priority(_)
                    )
            )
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
                    | Logs(_)
                    | Guard(_)
                    | Ai(_)
                    | About
                    | Extension(_)
                    | Credentials(_)
                    | Close
                    | Link(_)
                    | Configure(_)
                    | ChooseProvider(_)
                    | SetMailIcon(_)
                    | Authorize
                    | LoginMethod
                    | OAuthOptions
                    | ServerOptions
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
            Task(op) => {
                if let Err(e) = self.task_action(op, w, cx) {
                    if let Some(f) = &mut self.planner.form {
                        f.error = e.to_string();
                    } else if let Some(c) = &mut self.ai.chat {
                        c.error = e.to_string();
                    }
                    self.status = e.to_string();
                }
            }
            Ai(op) => self.ai_action(op, w, cx),
            Sidebar => self.toggle_sidebar(w, cx),
            Output(op) => self.output_action(op, w, cx),
            FilterDrafts if self.folder == self::Folder::Drafts => {
                self.review_drafts ^= true;
                self.first();
            }
            FilterDrafts => (),
            Folder(f) => {
                self.review_drafts = false;
                self.outputs.back = None;
                self.outputs.plan = None;
                if self.outputs.library {
                    self.query.clear();
                    self.search.update(cx, |s, cx| s.set_value("", w, cx));
                }
                self.outputs.library = false;
                self.planner.visible = false;
                self.planner.mail_board = false;
                self.folder = f;
                self.first()
            }
            Sort => {
                self.ascending = !self.ascending;
                self.first()
            }
            Find => self.search.update(cx, |s, cx| s.focus(w, cx)),
            Multi => {
                self.checked = if self.checked.is_some() {
                    None
                } else {
                    Some(Vec::new())
                };
                self.focus.focus(w, cx);
            }
            Check(i) => {
                use crate::store::chats::mail_ref;
                let Some(m) = self.mails.get(i) else { return };
                let key = mail_ref(m);
                let checked = self.checked.get_or_insert_with(|| {
                    self.selected
                        .filter(|&j| j != i)
                        .and_then(|j| self.mails.get(j))
                        .map(mail_ref)
                        .into_iter()
                        .collect()
                });
                if let Some(pos) = checked.iter().position(|k| k == &key) {
                    checked.remove(pos);
                } else if checked.len() < crate::ai::MAX_CHAT_MAILS {
                    checked.push(key);
                } else {
                    self.status = format!("最多同时附带 {} 封邮件", crate::ai::MAX_CHAT_MAILS);
                }
            }
            Select(i) => {
                self.focus.focus(w, cx);
                self.select(i, cx);
                if self.folder == self::Folder::Unread
                    && let Some(row) = self.visible().iter().position(|id| *id == i)
                {
                    self.list_scroll.scroll_to_item(row, ScrollStrategy::Top);
                }
            }
            Move(delta) => {
                let ids = self.visible();
                if let Some(pos) = ids.iter().position(|i| Some(*i) == self.selected) {
                    let next = pos.saturating_add_signed(delta);
                    if let Some(i) = ids.get(next) {
                        self.select(*i, cx);
                        // 切换后上一封已读邮件已从筛选结果移除，重新查找当前行。
                        if let Some(row) = self.visible().iter().position(|id| id == i) {
                            self.list_scroll.scroll_to_item(row, ScrollStrategy::Top);
                        }
                    }
                }
            }
            New => {
                if let Some(account) = self.profiles.current() {
                    self.start_edit(owl_app::tools::write_draft(account), w, cx)
                } else if self.profiles.accounts.is_empty() {
                    self.edit_account(None, w, cx)
                } else {
                    self.page = Some(Page::Accounts);
                    self.status = "请先启用发件邮箱".into();
                }
            }
            ShowCc => {
                if let Some(e) = &mut self.editor {
                    e.show_cc = true;
                    e.cc.update(cx, |s, cx| s.focus(w, cx));
                }
            }
            MoreFormat => {
                if let Some(e) = &mut self.editor {
                    e.more_format ^= true;
                }
            }
            Close => {
                if let Some(page) = &self.page
                    && !matches!(
                        page,
                        Page::Guard(_) | Page::Edit(_) | Page::Link(..) | Page::Remove(_)
                    )
                {
                    self.settings_route = Some(self.settings_destination(page));
                }
                if let Some(Page::Automation(f)) = &mut self.page
                    && let Some(origin) = f.origin.take()
                {
                    self.page = Some(Page::Guard(*origin));
                    self.status = "安全中心".into();
                    cx.notify();
                    return;
                }
                self.editor = None;
                self.page = None;
                self.focus.focus(w, cx);
                self.status = self.mailbox_status();
                if self.ai.resume.is_some() {
                    self.ai_action(Op::Open, w, cx);
                }
            }
            Sender(i) => {
                if let (Some(editor), Some(account)) = (&mut self.editor, self.profiles.sender(i)) {
                    editor.translation = None;
                    editor.sender = i;
                    if matches!(editor.rich.panel, Some(rich::Panel::Library(..))) {
                        editor.rich.panel = None;
                        editor.rich.library.clear();
                    }
                    editor.mail.from = account.address().into();
                    self.status = if protocol::simulated(account) {
                        format!("模拟发送 · {} · 仅保存在本机", account.address())
                    } else {
                        format!("发件邮箱 · {}", account.address())
                    };
                }
            }
            ResumeSettings => unreachable!(),
            Save | Send => self.save(matches!(action, Send), cx),
            Attach => self.attach(false, w, cx),
            Remove(i) => {
                if let Some(e) = &mut self.editor {
                    e.mail.files.remove(i);
                }
            }
            Link(op) => {
                if let Err(e) = self.link_action(op, cx) {
                    self.status = e.to_string();
                }
            }
            Extension(index) => {
                if let Some(entry) = self.extensions.get(index) {
                    let view = (entry.page.open)(entry.preferences.clone(), w, cx);
                    self.dismiss_assistant(cx);
                    self.focus.focus(w, cx);
                    self.status = self.mailbox_status();
                    self.page = Some(Page::Extension(index, view));
                }
            }
            Credentials(op) => self.credential_action(op, w, cx),
            Storage(op) => self.storage_action(op, w, cx),
            Guard(op) => self.guard_action(op, w, cx),
            Logs(op) => self.logs_action(op, w, cx),
            Settings | About | Configure(_) | ChooseProvider(_) | SetMailIcon(_) | Authorize
            | LoginMethod | OAuthOptions | ServerOptions | Connect | SaveAccount | Sync
            | Switch(_) | Filter(_) | All | Toggle(_) | ClearSecret(_) | ConfirmRemoval(_)
            | Forget(_) => {
                if matches!(action, Settings | About) {
                    self.dismiss_assistant(cx);
                }
                if let Err(e) = self.account_action(action, w, cx) {
                    if matches!(action, Authorize)
                        && let Some(Page::Edit(f)) = &mut self.page
                        && let Some(o) = &mut f.oauth
                    {
                        o.error = e.to_string();
                    }
                    self.status = e.to_string()
                }
            }
            _ => {
                let Some(i) = self.selected else { return };
                let m = &self.mails[i];
                match action {
                    Download(idx) if owl_app::safety::executable(&m.files[idx].name) => {
                        self.expand_content(i, cx);
                        self.status = "风险附件需在受限内容中确认保存，Owl 不会运行附件。".into();
                    }
                    Download(idx) => self.download(m.files[idx].clone(), cx),
                    Copy => {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            m.display_body().into_owned(),
                        ));
                        self.status = "正文已复制".into()
                    }
                    Reply | Forward => {
                        self.respond_with_layout(m.clone(), matches!(action, Forward), w, cx)
                    }
                    Edit => self.start_edit(m.clone(), w, cx),
                    _ => {
                        let Some(op) = link::apply_manual(&mut self.mails[i], action) else {
                            return;
                        };
                        self.persist_action(i, op, cx);
                        if !list_matches(self.folder, &self.mails[i], matches!(action, Star | Mark))
                        {
                            self.first()
                        }
                    }
                }
            }
        }
        cx.notify()
    }
}

#[cfg(all(debug_assertions, feature = "visual-tests"))]
pub use view::content_preview::reading::visual_mail;
#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use view::visual_bilingual;
