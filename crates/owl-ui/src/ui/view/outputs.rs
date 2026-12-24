//! Read local results only when their original message or the report library is on screen.
use super::*;
mod bilingual;
#[cfg(all(debug_assertions, feature = "visual-tests"))]
#[doc(hidden)]
pub use bilingual::visual_bilingual;
mod quick;
use crate::ai::Language;
mod reports;
use crate::store::{
    chats::{MailRef, mail_ref},
    results::{Artifact, Kind},
};
use assistant_view::answer;
use owl_app::automation::ReportType;
use quick::Quick;
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::ui) enum Mode {
    #[default]
    Original,
    Translation,
    Both,
}
#[derive(Clone, Copy)]
pub(in crate::ui) enum OutputOp {
    Library,
    Plan(ReportType),
    Pick(usize),
    Generate,
    CancelPlan,
    Return,
    Filter(Option<Kind>),
    Days(i64),
    Open(Uuid),
    Back,
    Mode(Mode),
    Collapse,
    Translate(Language),
    Legacy(Uuid),
    Detail,
    TranslationInfo,
    Resume(Uuid),
    DiscardProgress(Uuid),
    ZoomTranslation(i8),
    ToggleFold,
    TranslationText,
    CloseTranslation,
    Run(crate::ai::Kind, bool),
    Proposal(usize),
    CopyTemporary,
    Dismiss,
    Copy(Uuid),
    Confirm(Option<Uuid>),
    Delete(Uuid),
    Source(Uuid, usize),
    Refresh,
}
#[derive(Default)]
pub(in crate::ui) struct Outputs {
    pub(in crate::ui) library: bool,
    query: Option<Option<MailRef>>,
    revision: u64,
    dirty: bool,
    previews: std::collections::HashMap<Uuid, String>,
    loading: bool,
    error: bool,
    rows: Vec<Artifact>,
    selected: Option<Uuid>,
    confirm: Option<Uuid>,
    mode: Mode,
    show_original: bool,
    translation_info: bool,
    translation_text: bool,
    pub(super) reader_scroll: ScrollHandle,
    preview: Option<crate::ai::TranslatedLayout>,
    layout_cache:
        std::cell::RefCell<std::collections::HashMap<Uuid, Option<crate::ai::TranslatedLayout>>>,
    paused: Vec<Artifact>,
    resume: Option<Uuid>,
    paragraph: Option<(Uuid, Vec<[u8; 32]>)>,
    pub(super) translation_zoom: i8,
    pub(super) expanded_tail: bool,
    progress: Option<(u64, crate::ai::TranslationProgress)>,
    cancels: std::collections::HashMap<Uuid, tokio::sync::watch::Sender<bool>>,
    collapsed: bool,
    target: Option<Language>,
    detailed: bool,
    legacy: bool,
    source: Option<String>,
    quick: Quick,
    pending_results: std::collections::HashMap<MailRef, (crate::ai::Kind, Uuid)>,
    pub(in crate::ui) plan: Option<ReportType>,
    pub(in crate::ui) plan_id: u64,
    pub(in crate::ui) generated: Vec<Uuid>,
    pub(in crate::ui) chosen: std::collections::HashSet<String>,
    pub(in crate::ui) back: Option<(Option<Uuid>, String, MailRef)>,
    restore: Option<Uuid>,
    list_scroll: ScrollHandle,
    detail_scroll: ScrollHandle,
    kind: Option<Kind>,
    days: i64,
}
fn summary_preview(body: &str) -> String {
    let plain = rich::md::checked(body, |nodes, _| {
        nodes
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    })
    .unwrap_or_else(|| body.to_owned());
    let mut chars = plain.chars();
    let mut excerpt = chars.by_ref().take(150).collect::<String>();
    if chars.next().is_some() {
        excerpt.push('…');
    }
    excerpt
}
fn report_preview(body: &str) -> String {
    let line: String = body
        .lines()
        .find(|l| !l.trim().is_empty() && !l.contains(" 封 · "))
        .unwrap_or("")
        .chars()
        .take(240)
        .collect();
    rich::md::checked(&line, |nodes, _| {
        nodes.iter().map(ToString::to_string).collect::<String>()
    })
    .filter(|s| !s.trim().is_empty())
    .unwrap_or(line)
    .chars()
    .take(120)
    .collect()
}
impl Outputs {
    pub(in crate::ui) fn search_changed(&mut self) {
        self.selected = None;
        self.confirm = None;
    }
    pub(in crate::ui) fn changed(&mut self, source: Option<MailRef>) {
        if self.query.as_ref() == Some(&source) {
            self.dirty = true;
        }
    }
    pub(in crate::ui) fn invalidate(&mut self) {
        self.query = None;
        self.mode = Mode::Original;
        self.show_original = false;
        self.translation_info = false;
        self.translation_text = false;
        self.progress = None;
        self.paused.clear();
        self.paragraph = None;
        self.resume = None;
        self.expanded_tail = false;
        self.preview = None;
        self.reader_scroll = ScrollHandle::new();
        self.source = None;
        self.target = None;
        self.legacy = false;
        self.detailed = false;
        self.collapsed = true;
        self.quick = Quick::Idle;
        self.previews.clear();
        self.layout_cache.get_mut().clear();
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
        self.rows.clear();
        self.confirm = None;
        self.selected = None;
        self.error = false;
    }
    pub(super) fn translation_only(&self) -> bool {
        !self.library
            && matches!(self.mode, Mode::Translation | Mode::Both)
            && self.current(Kind::Translation).is_some()
    }
    fn current(&self, kind: Kind) -> Option<&Artifact> {
        let mut items = self.rows.iter().filter(|r| self.accepts(r, kind));
        items
            .clone()
            .find(|r| Some(r.id) == self.selected)
            .or_else(|| items.next())
    }
    fn accepts(&self, r: &Artifact, kind: Kind) -> bool {
        r.kind == kind
            && (kind != Kind::Translation
                || if self.legacy {
                    r.translation.is_none()
                } else {
                    r.translation
                        .as_ref()
                        .is_some_and(|t| Some(t.target.as_str()) == self.target.map(Language::code))
                })
    }
}
fn act(op: OutputOp) -> A {
    A::Output(op)
}
impl Owl {
    pub(super) fn load_outputs(&mut self, cx: &mut Context<Self>) {
        if self.page.is_some() || self.editor.is_some() {
            return;
        }
        let key = if self.outputs.library {
            None
        } else if let Some(m) = self.selected_mail().filter(|m| {
            !m.restricted() && !matches!(m.folder, Folder::Spam | Folder::Drafts | Folder::Trash)
        }) {
            Some(mail_ref(m))
        } else {
            if self.outputs.query.is_some() {
                self.outputs.invalidate();
            }
            return;
        };
        if self.outputs.query.as_ref() == Some(&key) {
            if !self.outputs.dirty {
                return;
            }
            // A background completion must not reset the current reading mode or report.
            self.outputs.dirty = false;
            self.outputs.revision = self.outputs.revision.wrapping_add(1);
        } else {
            self.outputs.invalidate();
            self.outputs.query = Some(key.clone());
            self.outputs.target = self.selected_mail().map(|m| Language::suggest(&m.body));
            if key.is_none() {
                self.outputs.selected = self.outputs.restore.take();
            } else {
                self.outputs.plan = None;
                if let Some((k, id)) = key
                    .as_ref()
                    .and_then(|key| self.outputs.pending_results.get(key))
                {
                    self.outputs.quick = Quick::Running(*k, *id);
                }
            }
            self.outputs.mode = Mode::Original;
            self.outputs.collapsed = true;
            self.outputs.loading = true;
        }
        let version = self.outputs.revision;
        let task = self.db.reader_results(key.clone());
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.outputs.revision != version {
                    return;
                }
                this.outputs.loading = false;
                this.outputs.error = false;
                if let Ok(Ok(mut rows)) = result {
                    if let Some(key) = key {
                        if let Some(m) = this.resolve_mail(&key) {
                            rows.retain(|r| r.matches(m));
                            this.outputs.source =
                                rows.iter().any(|r| r.translation.is_some()).then(|| {
                                    this.ai
                                        .settings
                                        .scoped([m.owner.as_str()], crate::ai::Source::Assistant)
                                        .access
                                        .controls
                                        .privacy
                                        .protect(m)
                                        .body
                                });
                        } else {
                            rows.clear()
                        }
                    }
                    this.outputs.error = false;
                    if this.outputs.library {
                        this.outputs.previews = rows
                            .iter()
                            .map(|r| (r.id, report_preview(&r.body)))
                            .collect();
                    }
                    this.outputs.layout_cache.get_mut().clear();
                    (this.outputs.paused, this.outputs.rows) =
                        rows.into_iter().partition(|r| r.progress.is_some());
                } else {
                    this.outputs.error = true
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn accessible(&self, item: &Artifact) -> bool {
        self.profiles
            .accounts
            .iter()
            .any(|a| self.profiles.includes(a) && a.key() == item.owner)
    }
    pub(in crate::ui) fn output_action(
        &mut self,
        op: OutputOp,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use OutputOp::*;
        let item = |id| {
            self.outputs
                .rows
                .iter()
                .find(|r| r.id == id && self.accessible(r))
        };
        match op {
            Library => {
                self.outputs.plan = None;
                self.outputs.back = None;
                self.outputs.restore = None;
                self.outputs.library = true;
                self.outputs.selected = None;
                self.planner.visible = false;
                self.planner.mail_board = false;
                self.checked = None;
                self.query.clear();
                self.search.update(cx, |s, cx| s.set_value("", w, cx));
                self.focus.focus(w, cx);
                self.status = "智能报告 · 当前邮箱视图".into();
            }
            Plan(ty) => self.plan_report(ty),
            Pick(i) => {
                if let Some(a) = self.profiles.accounts.get(i)
                    && let Some(ty) = self.outputs.plan
                    && self.report_exclusion(a, ty).is_none()
                    && !self.outputs.chosen.remove(&a.key())
                {
                    self.outputs.chosen.insert(a.key());
                }
            }
            CancelPlan => {
                self.outputs.plan = None;
                self.outputs.generated.clear();
            }
            Generate => {
                if let Some(ty) = self.outputs.plan
                    && self.outputs.library
                    && !self.ai.testing
                    && let Err(err) = self.manual_report(ty, cx)
                {
                    self.ai.report_message = err.to_string();
                }
            }
            Return => {
                if let Some((id, query, _)) = self.outputs.back.take() {
                    self.search
                        .update(cx, |s, cx| s.set_value(query.clone(), w, cx));
                    self.query = query;
                    if id.is_some() {
                        self.outputs.library = true;
                        self.outputs.restore = id;
                        self.status = "智能报告".into();
                    } else {
                        self.planner.mail_board = true;
                    }
                }
            }
            Filter(kind) => {
                self.outputs.kind = kind;
                self.outputs.selected = None;
            }
            Days(days) => {
                self.outputs.days = days;
                self.outputs.selected = None;
            }
            Refresh => self.outputs.invalidate(),
            Open(id) => {
                if item(id).is_some() {
                    if self.outputs.library {
                        self.outputs.detail_scroll.set_offset(Default::default());
                    }
                    self.outputs.selected = Some(id);
                }
            }
            Back => self.outputs.selected = None,
            Mode(mode) => {
                let handle = self.outputs.reader_scroll.clone();
                let ratio =
                    f32::from(-handle.offset().y) / f32::from(handle.max_offset().y).max(1.);
                w.on_next_frame(move |w, _| {
                    handle.set_offset(point(px(0.), -handle.max_offset().y * ratio.clamp(0., 1.)));
                    w.refresh();
                });
                self.outputs.show_original = mode == self::Mode::Original;
                self.outputs.mode = mode;
                self.outputs.collapsed = true;
            }
            ToggleFold => self.outputs.expanded_tail ^= true,
            ZoomTranslation(step) => {
                self.outputs.translation_zoom = if step == 0 {
                    0
                } else {
                    (self.outputs.translation_zoom + step).clamp(-2, 4)
                }
            }
            Resume(id) => {
                if !matches!(self.outputs.quick, Quick::Idle) || self.outputs.loading {
                    return;
                }
                let Some(lang) = self
                    .outputs
                    .paused
                    .iter()
                    .find(|a| a.id == id)
                    .and_then(|a| a.progress.as_ref())
                    .and_then(|p| Language::parse(&p.target))
                else {
                    return;
                };
                self.outputs.resume = Some(id);
                self.outputs.target = Some(lang);
                self.outputs.paragraph = None;
                self.outputs.mode = self::Mode::Original;
                self.outputs.show_original = false;
                self.output_action(Run(crate::ai::Kind::TranslateMail, false), w, cx);
            }
            DiscardProgress(id) => {
                if matches!(self.outputs.quick, Quick::Idle)
                    && let Some(p) = self.outputs.paused.iter().find(|a| a.id == id)
                {
                    let task = self.db.delete_result(p.owner.clone(), id);
                    cx.spawn(async move |this, cx| {
                        let ok = matches!(task.await, Ok(Ok(())));
                        let _ = this.update(cx, |this, cx| {
                            if ok {
                                this.outputs.paused.retain(|r| r.id != id);
                            } else {
                                this.status = "清除进度失败".into();
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            TranslationText => {
                self.outputs.translation_text ^= true;
                self.outputs.translation_info = false;
                self.outputs.mode = self::Mode::Translation;
            }
            TranslationInfo => self.outputs.translation_info ^= true,
            CloseTranslation => {
                self.outputs.show_original = false;
                self.outputs.translation_info = false;
                self.outputs.translation_text = false;
                self.outputs.mode = self::Mode::Original;
            }
            Detail => self.outputs.detailed ^= true,
            Legacy(id) => {
                if item(id).is_some_and(|r| r.kind == Kind::Translation && r.translation.is_none())
                {
                    self.outputs.legacy = true;
                    self.outputs.mode = self::Mode::Translation;
                    self.outputs.selected = Some(id);
                    self.outputs.collapsed = true;
                }
            }
            Translate(lang) => {
                if !matches!(self.outputs.quick, Quick::Idle | Quick::Error(..)) {
                    return;
                }
                self.outputs.quick = Quick::Idle;
                self.outputs.resume = None;
                self.outputs.paragraph = None;
                self.outputs.legacy = false;
                self.outputs.show_original = false;
                self.outputs.translation_info = false;
                self.outputs.translation_text = false;
                self.outputs.target = Some(lang);
                self.outputs.selected = None;
                self.outputs.mode = self::Mode::Original;
                if self.outputs.current(Kind::Translation).is_some() {
                    self.outputs.mode = self::Mode::Translation;
                    self.outputs.collapsed = true;
                } else if let Err(err) =
                    self.run_quick(crate::ai::Kind::TranslateMail, false, w, cx)
                {
                    self.outputs.quick =
                        Quick::Error(crate::ai::Kind::TranslateMail, err.to_string());
                }
            }
            Run(k, approved) => {
                if k == crate::ai::Kind::TranslateMail && !approved {
                    self.outputs.reader_scroll.set_offset(Default::default());
                    self.outputs.translation_text = false;
                }
                if !matches!(self.outputs.quick, Quick::Running(..))
                    && let Err(err) = self.run_quick(k, approved, w, cx)
                {
                    self.outputs.quick = Quick::Error(k, err.to_string());
                }
            }
            Proposal(i) => {
                if let Quick::Proposals(rows) = &self.outputs.quick
                    && let Some(t) = rows.get(i).cloned()
                {
                    if self.planner.candidates(vec![t.clone()], true).is_empty() {
                        self.status = "已添加该待办".into();
                    } else {
                        self.edit_todo(t, w, cx);
                    }
                }
            }
            Dismiss => {
                if let Quick::Running(_, token) = self.outputs.quick {
                    if let Some(stop) = self.outputs.cancels.remove(&token) {
                        let _ = stop.send(true);
                    }
                    self.outputs.dirty = true;
                    self.outputs.pending_results.retain(|_, (_, v)| *v != token);
                    if let Some(Some((owner, _))) = &self.outputs.query
                        && matches!(
                            self.outputs.quick,
                            Quick::Running(crate::ai::Kind::TranslateMail, _)
                        )
                    {
                        drop(self.db.delete_result(owner.clone(), token));
                        self.outputs.paused.retain(|r| r.id != token);
                    }
                }
                self.outputs.progress = None;
                self.outputs.paragraph = None;
                self.outputs.resume = None;
                self.outputs.preview = None;
                self.outputs.quick = Quick::Idle;
            }
            CopyTemporary => {
                if let Quick::Temporary(body, _) = &self.outputs.quick {
                    cx.write_to_clipboard(ClipboardItem::new_string(body.clone()));
                }
            }
            Collapse => {
                self.outputs.show_original = false;
                self.outputs.collapsed ^= true;
                self.outputs.detailed = false;
                self.outputs.mode = self::Mode::Original;
            }
            Copy(id) => {
                if let Some(r) = item(id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(r.body.clone()));
                    self.status = "已复制 AI 结果".into();
                }
            }
            Confirm(id) => {
                self.outputs.confirm = id;
                return;
            }
            Delete(id) => {
                if self.outputs.confirm == Some(id)
                    && let Some(r) = item(id)
                {
                    let req = self.db.delete_result(r.owner.clone(), id);
                    cx.spawn(async move |this, cx| {
                        let result = req.await;
                        let _ = this.update(cx, |this, cx| {
                            if matches!(result, Ok(Ok(()))) {
                                this.outputs.invalidate();
                                this.status = "已删除本机结果，保留原邮件和对话".into();
                            } else {
                                this.status = "删除失败，请刷新重试".into();
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            Source(id, i) => {
                if let Some(r) = item(id)
                    && let Some(key) = r.sources.get(i)
                    && let Some(index) = self
                        .mails
                        .iter()
                        .position(|m| m.owner == r.owner && m.id == *key)
                {
                    self.outputs.back =
                        Some((Some(id), self.query.clone(), mail_ref(&self.mails[index])));
                    self.view_original(index, w, cx);
                }
            }
        }
        self.outputs.confirm = None;
    }
    pub(super) fn report_nav(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        h_flex()
            .id("reports-nav")
            .h(px(32.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .rounded(px(6.))
            .cursor_pointer()
            .accessibility_id("智能报告")
            .text_color(rgb(if self.outputs.library { TEXT } else { SUB }))
            .when(self.outputs.library, |e| e.bg(rgb(SELECTED)))
            .when(!self.outputs.library, |e| e.hover(|e| e.bg(rgb(HOVER))))
            .on_click(cx.listener(|this, _, w, cx| this.act(act(OutputOp::Library), w, cx)))
            .child(icon(G::FileText, 16.))
            .when(!compact, |e| e.child("智能报告"))
            .when(compact, |e| {
                e.tooltip(|w, cx| tooltip::Tooltip::new("智能报告").build(w, cx))
            })
    }
    fn output_chip(
        &self,
        id: &'static str,
        label: &'static str,
        op: OutputOp,
        active: bool,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .label(label)
            .accessibility_label(label)
            .when(active, |b| b.primary())
            .on_click(cx.listener(move |this, _, w, cx| this.act(act(op), w, cx)))
    }
    fn result_body(&self, item: &Artifact, _width: f32, cx: &Context<Self>) -> Div {
        let id = item.id;
        let info = format!(
            "{} · {}{}",
            date(item.created, true),
            item.origin.map(|v| v.label()).unwrap_or("历史归档"),
            if item.model.is_empty() {
                String::new()
            } else {
                format!(" · {}", item.model)
            }
        );
        let mut box_ = v_flex().w_full().min_w_0().gap_2().flex_shrink_0().child(
            h_flex()
                .gap_1()
                .child(text(info, 12., DIM).min_w_0().flex_1().truncate())
                .child(self.tool(
                    ("copy-result", id.as_u128() as usize),
                    G::Copy,
                    "复制结果",
                    act(OutputOp::Copy(id)),
                    cx,
                ))
                .child(self.tool(
                    ("remove-result", id.as_u128() as usize),
                    G::Trash,
                    "删除结果",
                    act(OutputOp::Confirm(Some(id))),
                    cx,
                )),
        );
        if self.outputs.confirm == Some(id) {
            box_ = box_.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(text("永久删除此结果？保留原信和对话。", 12., SUB))
                    .child(self.button(
                        "cancel-remove-output",
                        G::X,
                        "取消",
                        act(OutputOp::Confirm(None)),
                        cx,
                    ))
                    .child(
                        self.button(
                            "confirm-remove-output",
                            G::Trash,
                            "确认删除",
                            act(OutputOp::Delete(id)),
                            cx,
                        )
                        .outline(),
                    ),
            );
        }
        if item.kind == Kind::Translation {
            return box_;
        }
        if item.kind == Kind::Summary && item.body.chars().count() > 150 {
            box_ = box_.child(self.button(
                "summary-detail",
                G::FileText,
                if self.outputs.detailed {
                    "精简摘要"
                } else {
                    "完整摘要"
                },
                act(OutputOp::Detail),
                cx,
            ));
            if !self.outputs.detailed {
                return box_
                    .child(text(summary_preview(&item.body), 14., TEXT).line_height(px(22.)));
            }
        }
        box_.child(answer::view(
            id,
            0,
            &item.body,
            answer::prepare(&item.body).as_ref(),
        ))
    }
    pub(super) fn paragraph_version(&self) -> Option<Uuid> {
        let item = self.outputs.current(Kind::Translation)?;
        (self.outputs.mode == Mode::Both
            && matches!(self.outputs.quick, Quick::Idle)
            && item
                .translation
                .as_ref()
                .is_some_and(|t| !t.automatic && !t.blocks.is_empty())
            && self.ai.settings.available(crate::ai::Kind::TranslateMail))
        .then_some(item.id)
    }
    pub(super) fn retranslate(
        &mut self,
        id: Uuid,
        keys: Vec<[u8; 32]>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paragraph_version() != Some(id) || keys.is_empty() {
            return;
        }
        self.outputs.paragraph = Some((id, keys));
        self.outputs.resume = None;
        self.outputs.progress = None;
        self.act(
            act(OutputOp::Run(crate::ai::Kind::TranslateMail, false)),
            w,
            cx,
        )
    }
    pub(super) fn translation_bar(&self, width: f32, cx: &Context<Self>) -> Option<Div> {
        let state = &self.outputs;
        if state.mode == Mode::Original && !state.show_original {
            return None;
        }
        let item = state.current(Kind::Translation)?;
        let mut row = h_flex().gap_1().flex_wrap().min_w_0();
        for (id, label, mode) in [
            ("original", "原文", Mode::Original),
            ("translation", "译文", Mode::Translation),
            ("both", "双语", Mode::Both),
        ] {
            row = row.child(self.output_chip(
                id,
                label,
                OutputOp::Mode(mode),
                state.mode == mode,
                cx,
            ));
        }
        if !state.legacy
            && let Some(lang) = state.target
        {
            row = row.child(self.language_selector(
                lang,
                lang.label(),
                OutputOp::Translate(lang),
                true,
                cx,
            ));
        }
        if item.translation.as_ref().is_some_and(|v| v.partial) {
            row = row.child(text("部分译文", 12., STAR));
        }
        row = row
            .child(spacer())
            .when(!state.translation_info, |r| {
                r.child(self.tool(
                    "copy-translation",
                    G::Copy,
                    "复制译文",
                    act(OutputOp::Copy(item.id)),
                    cx,
                ))
            })
            .child(self.tool(
                "translation-info",
                G::Info,
                "译文详情与版本",
                act(OutputOp::TranslationInfo),
                cx,
            ))
            .child(self.tool(
                "translation-close",
                G::X,
                "关闭翻译",
                act(OutputOp::CloseTranslation),
                cx,
            ));
        let mut bar = v_flex()
            .px_3()
            .py_1()
            .gap_1()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(row);
        if state.translation_info {
            let zoom = state.translation_zoom;
            bar = bar.child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(text("译文字号", 12., SUB))
                    .child(
                        self.output_chip(
                            "smaller-translation",
                            "−",
                            OutputOp::ZoomTranslation(-1),
                            false,
                            cx,
                        )
                        .disabled(zoom <= -2),
                    )
                    .child(self.output_chip(
                        "reset-translation",
                        ["80%", "90%", "100%", "110%", "120%", "130%", "140%"][(zoom + 2) as usize],
                        OutputOp::ZoomTranslation(0),
                        false,
                        cx,
                    ))
                    .child(
                        self.tool(
                            "larger-translation",
                            G::Plus,
                            "放大译文",
                            act(OutputOp::ZoomTranslation(1)),
                            cx,
                        )
                        .disabled(zoom >= 4),
                    )
                    .when(
                        item.translation
                            .as_ref()
                            .is_some_and(|t| !t.automatic && !t.blocks.is_empty())
                            && !state.translation_text
                            && !self.prefer_plain,
                        |e| e.child(text("双语排版中右键段落可复制或重译", 12., SUB)),
                    ),
            );
            bar = bar
                .child(self.result_body(item, width, cx))
                .child(
                    self.versions(item, cx)
                        .when(!state.legacy && !self.prefer_plain, |r| {
                            r.child(self.output_chip(
                                "translation-text",
                                if state.translation_text {
                                    "恢复原位排版"
                                } else {
                                    "查看纯译文"
                                },
                                OutputOp::TranslationText,
                                false,
                                cx,
                            ))
                        }),
                );
        }
        Some(bar)
    }
    pub(super) fn analysis_panel(&self, width: f32, cx: &Context<Self>) -> Option<Div> {
        let state = &self.outputs;
        if state.library || self.selected_mail().is_none() {
            return None;
        }
        if state.error {
            return None;
        }
        let summary = state.current(Kind::Summary);
        let translation = state
            .current(Kind::Translation)
            .filter(|_| self.text_translation_only());
        if (summary.is_none() || state.collapsed)
            && (translation.is_none() || state.mode == Mode::Original)
        {
            return None;
        }
        let mut panel = surface().px_3().py_2().gap_2().flex_shrink_0().min_w_0();
        if let Some(r) = summary.filter(|_| !state.collapsed) {
            panel = panel
                .child(
                    h_flex()
                        .gap_2()
                        .child(icon(G::Sparkles, 15.).text_color(rgb(ACCENT)))
                        .child(text("AI 摘要", 13., TEXT).font_weight(FontWeight::SEMIBOLD)),
                )
                .child(self.result_body(r, width, cx))
                .child(self.versions(r, cx));
        }
        if let Some(r) = translation.filter(|_| state.mode != Mode::Original) {
            panel = self.translated_body(panel, r, width);
        }
        Some(panel)
    }
    fn versions(&self, r: &Artifact, cx: &Context<Self>) -> Div {
        let same = self
            .outputs
            .rows
            .iter()
            .filter(|m| self.outputs.accepts(m, r.kind))
            .collect::<Vec<_>>();
        let mut row = h_flex().gap_1();
        if same.len() > 1 {
            let pos = same.iter().position(|m| m.id == r.id).unwrap_or(0);
            let id = (r.kind as usize) * 2;
            row = row
                .child(
                    self.tool(
                        ("version", id),
                        G::ChevronLeft,
                        "更新版本",
                        act(OutputOp::Open(same[pos.saturating_sub(1)].id)),
                        cx,
                    )
                    .disabled(pos == 0),
                )
                .child(text(
                    format!("第 {} / {} 版", same.len() - pos, same.len()),
                    12.,
                    DIM,
                ))
                .child(
                    self.tool(
                        ("version", id + 1),
                        G::ChevronRight,
                        "更早版本",
                        act(OutputOp::Open(same[(pos + 1).min(same.len() - 1)].id)),
                        cx,
                    )
                    .disabled(pos + 1 == same.len()),
                );
        }
        let k = if r.kind == Kind::Translation {
            crate::ai::Kind::TranslateMail
        } else {
            crate::ai::Kind::Summary
        };
        row.flex_wrap().child(spacer()).when(
            self.ai.settings.available(k)
                && (k != crate::ai::Kind::TranslateMail || !self.outputs.legacy),
            |e| {
                e.child(
                    self.button(
                        ("regenerate", r.kind as usize),
                        G::RefreshCw,
                        "重新生成",
                        act(OutputOp::Run(k, false)),
                        cx,
                    )
                    .disabled(!matches!(self.outputs.quick, Quick::Idle))
                    .tooltip("重新请求模型，可能产生费用"),
                )
            },
        )
    }
    pub(super) fn report_library(&self, cx: &Context<Self>) -> Div {
        let s = &self.outputs;
        let mut top = h_flex()
            .px_4()
            .py_2()
            .gap_2()
            .flex_wrap()
            .border_b_1()
            .border_color(rgb(EDGE))
            .flex_shrink_0();
        let selected = s
            .rows
            .iter()
            .find(|r| Some(r.id) == s.selected && self.accessible(r));
        if selected.is_some() && s.plan.is_none() {
            top = top.child(self.tool(
                "report-back",
                G::ChevronLeft,
                "返回报告列表",
                act(OutputOp::Back),
                cx,
            ));
        }
        top = top
            .child(heading("智能报告"))
            .child(spacer())
            .when(s.plan.is_none(), |e| {
                e.child(
                    self.button(
                        "reports-generate",
                        G::Sparkles,
                        "生成报告",
                        act(OutputOp::Plan(ReportType::ThisWeek)),
                        cx,
                    )
                    .outline()
                    .disabled(self.ai.reports_running),
                )
            })
            .child(self.button(
                "reports-timing",
                G::Clock,
                "定时设置",
                A::Ai(Op::ReportSettings),
                cx,
            ))
            .child(self.tool(
                "refresh-reports",
                G::RefreshCw,
                "刷新报告",
                act(OutputOp::Refresh),
                cx,
            ));
        let mut content = v_flex()
            .w_full()
            .max_w(px(920.))
            .min_w_0()
            .gap_3()
            .p_4()
            .flex_shrink_0();
        if !self.ai.report_message.is_empty() {
            content = content.child(text(self.ai.report_message.clone(), 13., SUB));
        }
        if !self.ai.pending.is_empty() {
            content = content.child(self.approval_link(false, cx));
        }
        if let Some(ty) = s.plan {
            content = content.child(self.report_form(ty, cx));
        } else if let Some(r) = selected {
            content = content
                .child(heading(&r.title))
                .child(text(mailbox(r), 13., SUB))
                .child(line())
                .child(self.result_body(r, 0., cx))
                .child(line())
                .child(heading("来源邮件"));
            if r.sources.is_empty() {
                content = content.child(text("历史报告未记录来源邮件明细。", 13., DIM));
            }
            for (i, key) in r.sources.iter().enumerate() {
                let source = self
                    .mails
                    .iter()
                    .find(|m| m.owner == r.owner && m.id == *key);
                content = content.child(
                    h_flex()
                        .gap_2()
                        .child(icon(G::Mail, 14.))
                        .child(
                            text(
                                source
                                    .map(|m| m.title())
                                    .unwrap_or("本机暂无此邮件")
                                    .to_owned(),
                                13.,
                                SUB,
                            )
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                        )
                        .child(
                            self.button(
                                ("report-mail", i),
                                G::ChevronRight,
                                "查看原信",
                                act(OutputOp::Source(r.id, i)),
                                cx,
                            )
                            .disabled(source.is_none() || self.busy),
                        ),
                );
            }
        } else {
            let mut tabs = h_flex().gap_1().flex_wrap();
            for (id, label, kind) in [
                ("all", "全部", None),
                ("day", "日报", Some(Kind::Daily)),
                ("week", "周报", Some(Kind::Weekly)),
            ] {
                tabs = tabs.child(self.output_chip(
                    id,
                    label,
                    OutputOp::Filter(kind),
                    s.kind == kind,
                    cx,
                ));
            }
            tabs = tabs.child(spacer());
            for (id, label, days) in [
                ("ever", "全部时间", 0),
                ("7d", "近 7 天", 7),
                ("30d", "近 30 天", 30),
            ] {
                tabs = tabs.child(self.output_chip(
                    id,
                    label,
                    OutputOp::Days(days),
                    s.days == days,
                    cx,
                ));
            }
            content = content.child(tabs);
            let mut count = 0usize;
            let since = Local::now().timestamp() - s.days * 86400;
            for r in &s.rows {
                if !self.accessible(r)
                    || s.kind.is_some_and(|k| r.kind != k)
                    || (s.days != 0 && r.created < since)
                    || (!self.query.is_empty()
                        && ![r.title.as_str(), r.body.as_str(), mailbox(r).as_str()]
                            .iter()
                            .any(|t| t.to_lowercase().contains(&self.query)))
                {
                    continue;
                }
                count += 1;
                let id = r.id;
                content = content.child(
                    surface()
                        .p_3()
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(icon(G::FileText, 16.).text_color(rgb(ACCENT)))
                                .child(
                                    text(r.title.clone(), 14., TEXT)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .min_w_0()
                                        .flex_1()
                                        .truncate(),
                                )
                                .child(
                                    self.button(
                                        ("read-report", count),
                                        G::ChevronRight,
                                        "查看报告",
                                        act(OutputOp::Open(id)),
                                        cx,
                                    )
                                    .outline(),
                                ),
                        )
                        .child(text(
                            format!(
                                "{} · {} · {}",
                                mailbox(r),
                                date(r.created, true),
                                r.origin.map(|o| o.label()).unwrap_or("历史归档")
                            ),
                            12.,
                            DIM,
                        ))
                        .child(
                            text(s.previews.get(&r.id).cloned().unwrap_or_default(), 13., SUB)
                                .truncate(),
                        ),
                );
            }
            if count == 0 {
                content=content.child(hint_box(if s.loading{"正在加载报告…"}else if s.error{"报告读取失败，请刷新重试。"}else{"当前筛选范围内暂无报告。可在 「生成报告」中选择日报或周报，或在「定时设置」中启用自动生成。"}));
            }
        }
        v_flex().flex_1().min_w_0().h_full().child(top).child(
            v_flex()
                .id(if s.plan.is_some() {
                    "report-plan"
                } else if selected.is_some() {
                    "report-detail"
                } else {
                    "report-list"
                })
                .track_scroll(if selected.is_some() {
                    &s.detail_scroll
                } else {
                    &s.list_scroll
                })
                .items_center()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(content),
        )
    }
}
fn mailbox(item: &Artifact) -> String {
    item.owner
        .rsplit_once('|')
        .map_or(item.owner.as_str(), |(email, _)| email)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Outputs, report_preview};
    #[test]
    fn changing_mail_resets_expansion_and_an_old_approval() {
        let mut s = Outputs {
            mode: super::Mode::Both,
            collapsed: false,
            quick: super::Quick::Review(crate::ai::Kind::Summary, 1, String::new()),
            ..Default::default()
        };
        s.invalidate();
        assert!(
            s.collapsed && s.mode == super::Mode::Original && matches!(s.quick, super::Quick::Idle)
        );
    }
    #[test]
    fn opening_a_generated_report_clears_incompatible_filters() {
        let id = uuid::Uuid::new_v4();
        let mut s = Outputs {
            plan: Some(super::ReportType::ThisWeek),
            days: 7,
            kind: Some(super::Kind::Daily),
            generated: vec![id],
            ..Default::default()
        };
        s.show_generated();
        assert_eq!(s.selected, Some(id));
        assert!(s.plan.is_none() && s.dirty && s.kind.is_none() && s.days == 0);
    }
    #[test]
    fn previews_do_not_show_markup_or_link_targets() {
        assert_eq!(
            super::summary_preview("**摘要** [文件](https://example.invalid)"),
            "摘要 文件"
        );
        assert_eq!(
            report_preview("\n## **项目** [进展](https://example.invalid)"),
            "项目 进展"
        );
    }
    #[test]
    fn background_work_is_scoped_to_the_current_result_view() {
        let key = ("a".into(), "1".into());
        let mut state = Outputs {
            query: Some(Some(key.clone())),
            ..Default::default()
        };
        state.changed(None);
        state.changed(Some(("b".into(), "1".into())));
        assert!(!state.dirty);
        state.changed(Some(key));
        assert!(state.dirty);
    }
}
