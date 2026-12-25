//! 本机和服务商分别保留结果，同一运行可展开查看全部状态变化。
//! @author Andersen
use super::*;
use crate::ui::permissions::Panel;
use crate::ui::{assistant::Form, control::Pick};
use uuid::Uuid;

/// 将流程内部状态转换为可见说明。
pub(super) fn status(s: &str) -> (&'static str, u32) {
    match s {
        "queued" => ("排队中", palette().sub),
        "running" => ("执行中", palette().info),
        "retrying" => ("等待重试", palette().star),
        "approved" => ("已批准", palette().info),
        "waiting" => ("待审批", palette().star),
        "submitting" => ("提交中", palette().info),
        "done" => ("已完成", palette().success),
        "rejected" => ("已拒绝", palette().sub),
        "partial" => ("部分失败", palette().star),
        "failed" => ("失败", palette().error),
        "expired" => ("已过期", palette().dim),
        "uncertain" => ("需核对", palette().star),
        "interrupted" => ("已中断", palette().star),
        "cancelled" => ("已取消", palette().dim),
        "skipped" => ("已跳过", palette().dim),
        _ => ("未知状态", palette().dim),
    }
}
/// 格式化执行记录中的本地时间。
fn time(at: i64) -> String {
    DateTime::from_timestamp(at, 0)
        .map(|t| t.with_timezone(&Local).format("%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}
impl Owl {
    /// 展示任务筛选、执行步骤与异常处理入口。
    pub(super) fn execution_page(&self, f: &Form, changed: bool, cx: &Context<Self>) -> Div {
        let disabled = changed || self.busy;
        let mut bar = h_flex().gap_1().flex_wrap();
        for (i, label) in ["全部", "收件与报告", "服务商联动", "待审批", "需处理"]
            .into_iter()
            .enumerate()
        {
            bar = bar.child(
                Button::new(("run-filter", i))
                    .ghost()
                    .small()
                    .label(label)
                    .when(i == self.ai.run_filter, |b| b.primary())
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.act(A::Ai(Op::RunFilter(i)), w, cx)),
                    ),
            );
        }
        let filter = f
            .protect
            .filter
            .and_then(|i| self.profiles.accounts.get(i))
            .map(Account::key);
        let search = f
            .protect
            .search
            .as_ref()
            .map(|v| v.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let mut options = vec![(Pick::Filter(None), "全部邮箱".into())];
        options.extend(
            self.profiles
                .accounts
                .iter()
                .enumerate()
                .rev()
                .map(|(i, a)| (Pick::Filter(Some(i)), a.address().into())),
        );
        let range = f.protect.days;
        let cutoff = if range == 0 {
            0
        } else {
            Local::now().timestamp() - i64::from(range) * 86400
        };
        let filters = h_flex()
            .gap_2()
            .flex_wrap()
            .child(self.select_policy("run-account", Pick::Filter(f.protect.filter), options, cx))
            .child(
                self.select_policy(
                    "run-range",
                    Pick::Time(range),
                    [0, 1, 7, 30, 90]
                        .map(|n| {
                            (
                                Pick::Time(n),
                                if n == 0 {
                                    "全部时间".into()
                                } else {
                                    format!("近 {n} 天")
                                },
                            )
                        })
                        .to_vec(),
                    cx,
                ),
            )
            .when_some(f.protect.search.as_ref(), |e, v| {
                e.child(div().min_w(px(180.)).flex_1().child(control(v)))
            });
        let rows: Vec<_> = self
            .ai
            .runs
            .iter()
            .filter(|r| {
                r.updated >= cutoff
                    && filter.as_ref().is_none_or(|k| k == &r.account)
                    && (search.is_empty()
                        || [&r.id, &r.label, &r.account, &r.detail]
                            .into_iter()
                            .any(|v| v.to_lowercase().contains(&search))
                        || r.events
                            .iter()
                            .any(|ev| ev.detail.to_lowercase().contains(&search)))
            })
            .filter(|r| match self.ai.run_filter {
                1 => !r.remote,
                2 => r.remote,
                3 => r.state == "waiting",
                4 => matches!(
                    r.state.as_str(),
                    "uncertain" | "interrupted" | "failed" | "partial"
                ),
                _ => true,
            })
            .collect();
        let limit = 40 + self.ai.run_more;
        let page = v_flex()
            .gap_3()
            .child(filters)
            .child(bar.child(spacer()).child(self.button(
                "refresh-runs",
                G::RefreshCw,
                "刷新",
                A::Ai(Op::RefreshRuns),
                cx,
            )))
            .child(text(
                format!(
                    "共 {} 项 · 展开查看执行过程。本机与服务商分别记录，重试只提交未完成的写回。",
                    rows.len()
                ),
                12.,
                palette().dim,
            ));
        if rows.is_empty() {
            return page.child(
                surface()
                    .p_6()
                    .child(text("暂无匹配的执行记录", 13., palette().sub).text_center()),
            );
        }
        let mut list = surface().overflow_hidden().flex_shrink_0();
        for (i, r) in rows.iter().take(limit).enumerate() {
            let Ok(id) = Uuid::parse_str(&r.id) else {
                continue;
            };
            let open = self.ai.run_detail == Some(id);
            let (badge, color) = status(&r.state);
            let account = self
                .profiles
                .accounts
                .iter()
                .find(|a| a.key() == r.account)
                .map(Account::address)
                .unwrap_or("已移除邮箱");
            let subject = if r.title.is_empty() {
                r.label.clone()
            } else {
                format!("{} · {}", r.label, r.title)
            };
            let head = h_flex()
                .gap_3()
                .w_full()
                .child(icon(if r.remote { G::RefreshCw } else { G::Workflow }, 16.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            text(subject.clone(), 13.5, palette().text)
                                .truncate()
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            text(format!("{account} · {}", r.detail), 12., palette().dim)
                                .truncate(),
                        ),
                )
                .child(text(badge, 12., color))
                .child(text(time(r.updated), 12., palette().dim))
                .child(icon(if open { G::ChevronUp } else { G::ChevronDown }, 14.));
            list =
                list.when(i > 0, |e| e.child(line())).child(
                    Button::new(("task-run", i))
                        .ghost()
                        .w_full()
                        .h(px(66.))
                        .px_4()
                        .rounded_none()
                        .child(head)
                        .accessibility_label(format!("{} · {badge}", subject))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.act(A::Ai(Op::RunDetail(id)), w, cx)
                        })),
                );
            if open {
                let mut detail = v_flex().px_4().pb_4().pt_2().gap_2();
                for ev in &r.events {
                    let (label, tint) = status(&ev.state);
                    detail = detail.child(
                        h_flex()
                            .gap_3()
                            .child(text(time(ev.at), 12., palette().dim))
                            .child(text(label, 12., tint).w(px(60.)))
                            .child(
                                text(ev.detail.clone(), 12.5, palette().sub)
                                    .min_w_0()
                                    .flex_1(),
                            ),
                    );
                }
                let parent = r
                    .parent
                    .as_ref()
                    .map_or(String::new(), |p| format!(" · 本机任务 {}", &p[..8]));
                detail = detail.child(text(
                    format!("运行编号 {}{parent}", r.id),
                    12.,
                    palette().dim,
                ));
                if r.state == "waiting" {
                    detail = detail.child(h_flex().child(self.button(
                        ("review-run", i),
                        G::ShieldCheck,
                        "查看审批",
                        A::Ai(Op::AccessPanel(Panel::History)),
                        cx,
                    )));
                }
                if r.remote && matches!(r.state.as_str(), "failed" | "uncertain") {
                    let failed = r.state == "failed";
                    if !failed {
                        detail=detail.child(hint_box("提交结果不确定，已暂停这封邮件后续写回。请先在服务商核对，再结束任务。不会自动重复移动。"));
                    }
                    detail = detail.child(
                        h_flex()
                            .gap_2()
                            .child(spacer())
                            .child(
                                self.button(
                                    ("close-run", i),
                                    G::X,
                                    if failed {
                                        "停止重试"
                                    } else {
                                        "已核对，结束写回"
                                    },
                                    A::Ai(Op::ResolveSubmission(id, false)),
                                    cx,
                                )
                                .disabled(disabled),
                            )
                            .when(failed, |e| {
                                e.child(
                                    self.button(
                                        ("retry-run", i),
                                        G::RefreshCw,
                                        "重试写回",
                                        A::Ai(Op::ResolveSubmission(id, true)),
                                        cx,
                                    )
                                    .primary()
                                    .disabled(disabled),
                                )
                            }),
                    );
                }
                list = list.child(detail);
            }
        }
        page.child(list).when(rows.len() > limit, |e| {
            e.child(self.button(
                "more-runs",
                G::ChevronDown,
                "加载更多",
                A::Ai(Op::MoreRuns),
                cx,
            ))
        })
    }
}
