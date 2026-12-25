//! 重复周期的临时编辑只存在于弹出菜单。点击完成后才更新表单，沿用页面的统一保存操作。
//! @author Andersen
use super::*;
use crate::ui::assistant::{AutomationForm, RepeatPanel};
use gpui_kit::component::popover::Popover;

/// 从周一开始的日历顺序。
const WEEK: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
/// 常用的周内重复组合。
const PRESETS: [(&str, [bool; 7]); 3] = [
    ("每天", [true; 7]),
    ("工作日", [true, true, true, true, true, false, false]),
    ("周末", [false, false, false, false, false, true, true]),
];

/// 检查当前日期组合是否命中预设。
fn preset(days: [bool; 7]) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(_, d)| *d == days)
        .map(|(label, _)| *label)
}

/// 将选中日期压缩为可读说明。
fn repeat_label(days: [bool; 7]) -> String {
    if let Some(name) = preset(days) {
        return name.into();
    }
    let names: Vec<_> = WEEK
        .into_iter()
        .zip(days)
        .filter_map(|(day, on)| on.then_some(day))
        .collect();
    if names.is_empty() {
        return "选择星期".into();
    }
    format!("每周{}", names.join("、"))
}

impl Owl {
    /// 选择预设或自定义重复日期。
    fn repeat_panel(&mut self, i: usize, panel: Option<RepeatPanel>, cx: &mut Context<Self>) {
        if let Some(Page::Automation(f)) = &mut self.page
            && (panel.is_some() || f.repeat.is_some_and(|(open, _)| open == i))
        {
            f.repeat = panel.map(|p| (i, p));
            cx.notify();
        }
    }

    /// 展示常用重复方式。
    fn presets(&self, i: usize, days: [bool; 7], cx: &Context<Self>) -> Div {
        let mut rows = v_flex().gap_1();
        for (index, (name, value)) in PRESETS.into_iter().enumerate() {
            let detail = ["", "周一至周五", "周六、周日"][index];
            rows = rows.child(
                Button::new(("repeat-preset", i * 3 + index))
                    .ghost()
                    .w_full()
                    .px_2()
                    .h(px(32.))
                    .accessibility_label(format!("{name} {detail}"))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(text(name, 13., palette().text))
                            .child(text(detail, 12., palette().dim))
                            .child(spacer())
                            .when(value == days, |e| e.child(icon(G::Check, 15.))),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(A::Ai(Op::Days(i, value)), w, cx)
                    })),
            );
        }
        rows.child(line()).child(
            Button::new(("custom-repeat", i))
                .ghost()
                .w_full()
                .h(px(32.))
                .px_2()
                .accessibility_label("自定义星期")
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(text("自定义星期", 13., palette().text))
                        .child(spacer())
                        .when(preset(days).is_none(), |e| e.child(icon(G::Check, 15.)))
                        .child(icon(G::ChevronRight, 14.).text_color(rgb(palette().dim))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let draft = if preset(days).is_some() {
                        [false; 7]
                    } else {
                        days
                    };
                    this.repeat_panel(i, Some(RepeatPanel::Custom(draft)), cx);
                })),
        )
    }

    /// 逐日调整每周执行安排。
    fn weekdays(&self, i: usize, draft: [bool; 7], cx: &Context<Self>) -> Div {
        let mut choices = h_flex().justify_between().w_full();
        for (j, label) in WEEK.into_iter().enumerate() {
            let mut next = draft;
            next[j] = !draft[j];
            choices = choices.child(
                Button::new(("report-day", i * 7 + j))
                    .ghost()
                    .rounded_full()
                    .size(px(30.))
                    .p_0()
                    .when(draft[j], |b| b.primary())
                    .accessibility_label(format!(
                        "周{label}{}",
                        if draft[j] { "，已选中" } else { "" }
                    ))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.repeat_panel(i, Some(RepeatPanel::Custom(next)), cx)
                    })),
            );
        }
        v_flex()
            .gap_3()
            .p_1()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(("repeat-back", i))
                            .ghost()
                            .size(px(24.))
                            .p_0()
                            .accessibility_label("返回重复周期")
                            .child(icon(G::ChevronLeft, 15.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.repeat_panel(i, Some(RepeatPanel::Presets), cx)
                            })),
                    )
                    .child(text("自定义星期", 13., palette().text).font_weight(FontWeight::MEDIUM))
                    .child(spacer())
                    .child(text("可多选", 12., palette().dim)),
            )
            .child(choices)
            .child(line())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        text(
                            if draft.contains(&true) {
                                repeat_label(draft)
                            } else {
                                "请至少选择一天".into()
                            },
                            12.,
                            palette().sub,
                        )
                        .flex_1(),
                    )
                    .child(
                        Button::new(("repeat-done", i))
                            .primary()
                            .small()
                            .h(px(ACTION_HEIGHT))
                            .px_3()
                            .label("完成")
                            .disabled(!draft.contains(&true) || self.busy)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.act(A::Ai(Op::Days(i, draft)), w, cx)
                            })),
                    ),
            )
    }

    /// 组合报告的时刻与重复设置。
    pub(super) fn timing(&self, f: &AutomationForm, i: usize, cx: &Context<Self>) -> Div {
        let days = if i == 0 {
            f.rules.daily.days
        } else {
            f.rules.weekly.days
        };
        let label = repeat_label(days);
        let panel = f.repeat.filter(|(open, _)| *open == i).map(|(_, p)| p);
        let trigger = Button::new(("select-repeat", i))
            .small()
            .ghost()
            .bg(rgb(palette().field))
            .h(px(ACTION_HEIGHT))
            .px_2()
            .disabled(self.busy)
            .accessibility_label(format!(
                "{}重复周期，{label}",
                if i == 0 {
                    "昨日重要邮件汇总"
                } else {
                    "本周工作报告"
                }
            ))
            .child(
                h_flex()
                    .gap_2()
                    .min_w(px(114.))
                    .child(text(label, 13., palette().text))
                    .child(spacer())
                    .child(icon(G::ChevronDown, 14.).text_color(rgb(palette().sub))),
            );
        let menu = Popover::new(("repeat-menu", i))
            .open(panel.is_some())
            .on_open_change(cx.listener(move |this, open: &bool, _, cx| {
                this.repeat_panel(i, open.then_some(RepeatPanel::Presets), cx)
            }))
            .trigger(trigger)
            .p_2()
            .bg(rgb(palette().list))
            .when_some(panel, |menu, p| match p {
                RepeatPanel::Presets => menu.w(px(202.)).child(self.presets(i, days, cx)),
                RepeatPanel::Custom(draft) => menu.w(px(288.)).child(self.weekdays(i, draft, cx)),
            });
        h_flex()
            .pl(px(44.))
            .pb_4()
            .gap_5()
            .flex_wrap()
            .child(
                h_flex()
                    .gap_2()
                    .child(text("重复", 12.5, palette().sub))
                    .child(menu),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(text("执行时间", 12.5, palette().sub))
                    .child(
                        div().w(px(104.)).child(
                            control(&f.times[i])
                                .prefix(icon(G::Clock, 14.))
                                .disabled(self.busy),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PRESETS, repeat_label};
    /// 以日历顺序显示预设与自定义日期。
    #[test]
    fn summarizes_presets_and_custom_days_in_calendar_order() {
        for (name, days) in PRESETS {
            assert_eq!(repeat_label(days), name);
        }
        assert_eq!(
            repeat_label([false, false, false, false, true, false, false]),
            "每周五"
        );
        assert_eq!(
            repeat_label([true, false, true, false, true, false, false]),
            "每周一、三、五"
        );
        assert_eq!(repeat_label([false; 7]), "选择星期");
    }
}
