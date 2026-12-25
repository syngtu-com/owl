//! 选择报告范围并定位新生成的报告。
//! @author Andersen
use super::*;
impl Outputs {
    /// 在当前结果页定位新生成的报告。
    pub(in crate::ui) fn show_generated(&mut self) {
        self.plan = None;
        self.selected = self.generated.first().copied();
        self.kind = None;
        self.days = 0;
        self.dirty = true;
    }
}
impl Owl {
    /// 按报告类型准备可选邮箱集合。
    pub(super) fn plan_report(&mut self, ty: ReportType) {
        if self.ai.reports_running {
            return;
        }
        self.ai.report_message.clear();
        self.outputs.plan = Some(ty);
        self.outputs.plan_id = self.outputs.plan_id.wrapping_add(1);
        self.outputs.generated.clear();
        self.outputs.chosen = self
            .profiles
            .accounts
            .iter()
            .filter(|a| self.report_exclusion(a, ty).is_none())
            .map(Account::key)
            .collect();
        self.outputs.list_scroll.set_offset(Default::default());
        self.outputs.detail_scroll.set_offset(Default::default());
    }
    /// 在生成前展示时间范围与账号选择。
    pub(super) fn report_form(&self, ty: ReportType, cx: &Context<Self>) -> Div {
        let busy = self.busy || self.ai.reports_running || self.ai.testing;
        let mut row = h_flex().gap_2().flex_wrap();
        for (id, t, name) in [
            ("week", ReportType::ThisWeek, "本周工作报告"),
            ("day", ReportType::Yesterday, "昨日重要邮件汇总"),
        ] {
            row = row.child(
                self.output_chip(id, name, OutputOp::Plan(t), ty == t, cx)
                    .disabled(busy),
            );
        }
        let mut body = surface().p_4().gap_3().child(row).child(text(
            if ty == ReportType::ThisWeek {
                "本周一至今的收发邮件，汇总进展、风险和后续计划。"
            } else {
                "昨日未关联本机回复的星标、重要象限及重要客户来信。"
            },
            13.,
            palette().sub,
        ));
        let mut count = 0;
        for (i, a) in self
            .profiles
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| self.profiles.includes(a))
        {
            let reason = self.report_exclusion(a, ty);
            let picked = self.outputs.chosen.contains(&a.key()) && reason.is_none();
            count += usize::from(picked);
            body = body.child(line()).child(
                h_flex()
                    .gap_2()
                    .child(self.mailbox_avatar(a, 20.))
                    .child(
                        text(a.address(), 13., palette().text)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        self.button(
                            ("report-account", i),
                            if picked { G::Check } else { G::Mail },
                            reason.unwrap_or(if picked { "已选择" } else { "选择" }),
                            act(OutputOp::Pick(i)),
                            cx,
                        )
                        .disabled(reason.is_some() || busy)
                        .when(picked, |b| {
                            b.bg(rgb(palette().selected))
                                .text_color(rgb(palette().accent))
                        }),
                    ),
            );
        }
        if count == 0 {
            body = body.child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(text("请选择可用邮箱", 12., palette().star))
                    .child(self.button(
                        "report-settings",
                        G::Settings,
                        "AI 模型",
                        A::Ai(Op::Settings),
                        cx,
                    ))
                    .child(self.button(
                        "report-perm",
                        G::ShieldCheck,
                        "权限管理",
                        A::Ai(Op::PermissionsPage),
                        cx,
                    )),
            );
        }
        body.child(line()).child(hint_box(format!("{} · 将按邮箱生成 {count} 份报告。每份最多向模型提供 50 封邮件的时间、联系人、主题与正文片段，共 3,000 字以内，可能产生费用。仅本次生效。",self.ai.settings.current().map_or("未启用模型",|c|c.model.as_str()))))
          .child(h_flex().gap_2().justify_end().child(self.button("leave-plan",G::ChevronLeft,"返回",act(OutputOp::CancelPlan),cx))
          .child(self.button("run-report",G::Sparkles,"确认生成",act(OutputOp::Generate),cx).primary().disabled(busy||count==0||count!=self.outputs.chosen.len())))
    }
}
