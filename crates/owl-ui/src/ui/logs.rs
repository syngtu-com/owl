//! 按活动来源筛选和展示已脱敏的运行记录。
//! @author Andersen
use super::*;
use crate::store::diagnostics::{Entry, Level, Module, Snapshot};
/// 本机活动与诊断页操作。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum LogAction {
    /// 展示活动面板。
    Open,
    /// 从存储重新查询。
    Refresh,
    /// 按严重程度筛选。
    Level(Option<Level>),
    /// 按模块筛选。
    Module(Option<Module>),
    /// 限定最近天数。
    Days(u8),
    /// 展开记录详情。
    Expand(i64),
    /// 复制经过处理的诊断信息。
    Copy(i64),
    /// 加载更多记录。
    More,
    /// 恢复初始筛选条件。
    Reset,
    /// 切换活动类别。
    Activity(Activity),
    /// 查看任务运行历史。
    Runs,
    /// 查看模型调用明细。
    Calls,
    /// 导出用户选定的诊断信息。
    Export,
}
/// 统一活动记录的来源分类。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Activity {
    /// 综合活动视图。
    All,
    /// 后台任务历史。
    Tasks,
    /// 授权决策历史。
    Decisions,
    /// 模型调用记录。
    Model,
    /// 系统诊断事件。
    System,
}
/// 本机活动页查询和分页状态。
pub(super) struct LogPanel {
    /// 当前选择的活动来源。
    pub activity: Activity,
    /// 文本检索输入框。
    pub search: Field,
    /// 严重程度筛选条件。
    pub level: Option<Level>,
    /// 当前模块范围。
    pub module: Option<Module>,
    /// 保留在查询中的最近天数。
    pub days: u8,
    /// 当前展开的事件编号。
    pub expanded: Option<i64>,

    /// 是否正在读取存储。
    pub loading: bool,
    /// 显示记录数量上限。
    pub limit: usize,
    /// 最近一次查询得到的诊断快照。
    pub snapshot: Option<Snapshot>,
    /// 当前复制或导出结果。
    pub message: String,
}
impl LogPanel {
    /// 组织可见的活动记录。
    pub fn rows(&self) -> &[Entry] {
        self.snapshot.as_ref().map_or(&[], |s| &s.rows)
    }
    /// 根据界面条件筛选本机事件。
    pub fn filtered(&self, cx: &App) -> Vec<&Entry> {
        let q = self.search.read(cx).value().trim().to_lowercase();
        let since = Local::now().timestamp() - i64::from(self.days) * 86400;
        self.rows()
            .iter()
            .filter(|row| {
                let d = row.event.detail();
                row.at >= since
                    && self.level.is_none_or(|l| d.level == l)
                    && self.module.is_none_or(|m| d.module == m)
                    && (q.is_empty() || row.summary().to_lowercase().contains(&q))
            })
            .collect()
    }
    /// 选择筛选后的起始显示项。
    fn first(&mut self) {
        self.limit = 30;
        self.expanded = None;
    }
}
impl Owl {
    /// 分派活动查询、复制及导出操作。
    pub(super) fn logs_action(&mut self, op: LogAction, w: &mut Window, cx: &mut Context<Self>) {
        use LogAction::*;
        if op == Open {
            self.dismiss_assistant(cx);
            let search = field("搜索操作、模型、运行编号或错误码", "", w, cx);
            cx.subscribe(&search, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Some(Page::Logs(panel)) = &mut this.page
                {
                    panel.first();
                    cx.notify();
                }
            })
            .detach();
            self.page = Some(Page::Logs(LogPanel {
                search,
                level: None,
                module: None,
                days: 30,
                expanded: None,
                activity: self::Activity::All,
                loading: false,
                limit: 30,
                snapshot: None,
                message: String::new(),
            }));
            self.status = "活动记录 · 仅保存在本机".into();
        }
        if matches!(op, Open | Refresh) {
            self.refresh_runs(cx);
        }
        let Some(Page::Logs(p)) = &mut self.page else {
            return;
        };
        if p.loading && !matches!(op, Activity(_)) {
            return;
        }
        match op {
            Runs | Calls => {
                let runs = op == Runs;
                self.ai_action(
                    if runs {
                        Op::PermissionsPage
                    } else {
                        Op::Settings
                    },
                    w,
                    cx,
                );
                self.ai_action(
                    if runs {
                        Op::AccessPanel(permissions::Panel::Runs)
                    } else {
                        Op::Tab(assistant::Tab::Logs)
                    },
                    w,
                    cx,
                );
            }
            Activity(a) => {
                p.activity = a;
                p.first();
                p.level = None;
                p.module = None;
            }
            Open | Refresh => {
                p.loading = true;
                p.message.clear();
                let id = p.search.entity_id();
                let task = self.db.runtime_logs(None);
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(Page::Logs(p)) = &mut this.page
                            && p.search.entity_id() == id
                        {
                            p.loading = false;
                            match result {
                                Ok(Ok(data)) => {
                                    p.snapshot = Some(data);
                                    this.status = format!(
                                        "活动记录 · 更新于 {}",
                                        Local::now().format("%H:%M:%S")
                                    );
                                }
                                _ => p.message = "读取运行日志失败，请检查本地存储。".into(),
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Level(level) => {
                p.first();
                p.level = level;
            }
            Module(m) => {
                p.first();
                p.module = m;
            }
            Days(n) => {
                p.first();
                p.days = n;
            }
            Reset => {
                p.first();
                p.level = None;
                p.module = None;
                p.days = 30;
                p.search.update(cx, |s, cx| s.set_value("", w, cx));
            }

            Expand(id) => p.expanded = (p.expanded != Some(id)).then_some(id),
            More => p.limit += 30,
            Copy(id) => {
                if let Some(row) = p.rows().iter().find(|r| r.id == id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(row.summary()));
                    self.status = "已复制日志详情".into();
                }
            }
            Export => {
                let rows = p.filtered(cx);
                if rows.is_empty() {
                    return;
                }
                let text = rows
                    .into_iter()
                    .map(Entry::summary)
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let path = cx.prompt_for_new_path(
                    &dirs::download_dir().unwrap_or_else(std::env::temp_dir),
                    Some(&format!(
                        "Owl-logs-{}.txt",
                        Local::now().format("%Y%m%d-%H%M%S")
                    )),
                );
                let rt = self.runtime.clone();
                cx.spawn(async move |this, cx| {
                    let result: Result<_> = async {
                        let Some(file) = path.await?? else {
                            return Ok("已取消导出");
                        };
                        rt.spawn_blocking(move || {
                            use std::io::Write;
                            std::fs::File::create_new(file)?.write_all(text.as_bytes())
                        })
                        .await??;
                        Ok("已导出筛选结果")
                    }
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        this.status = result
                            .unwrap_or("日志导出失败，请选择未使用的文件名和可写的目录")
                            .into();
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}
