//! Unsaved permission edits live on the settings form. Simulations only inspect metadata.
//! @author Andersen
use super::assistant::Form;
use super::*;
use crate::ai::{self, Budget, Overflow, RuleId, Settings, Source};
use anyhow::{Result, ensure};
/// 隐私、用量和模拟检查的交互选项。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    /// 切换隐私规则所属邮箱。
    Privacy(Option<usize>),
    /// 选择允许的传输方式。
    Mode(usize),
    /// 切换指定模型目标的许可。
    Target(usize),
    /// 选择传输前省略的字段。
    Hide(ai::Field),
    /// 切换电话号码脱敏。
    Phone,
    /// 切换邮箱地址脱敏。
    Email,
    /// 选择模拟检查所用账号。
    Account(usize),
    /// 选择模拟请求的入口。
    Source(Source),
    /// 选择需要模拟的操作。
    Action(usize),
    /// 选择用于评估的模型配置。
    Model(Option<usize>),
    /// 选择全局或单个连接的预算。
    Budget(Option<usize>),
    /// 调整触及上限后的处理方式。
    Overflow(Overflow),
    /// 设置预警百分比。
    Warn(u8),
    /// 调整历史保留天数。
    Days(u16),
    /// 按密钥筛选调用记录。
    Filter(Option<usize>),
    /// 指定调用历史的时间范围。
    Time(u16),
    /// 请求清除历史记录。
    Clear,
    /// 确认当前清理动作。
    Confirm,
}
/// 附加保护设置的编辑状态。
#[derive(Default)]
pub(super) struct Controls {
    /// 当前编辑隐私规则的邮箱。
    pub owner: Option<usize>,
    /// 模拟操作使用的账号。
    pub account: Option<usize>,
    /// 模拟操作的触发来源。
    pub source: Option<Source>,
    /// 模拟操作的类别下标。
    pub action: usize,
    /// 模拟请求的模型编号。
    pub model: Option<usize>,
    /// 预算所属的连接编号。
    pub budget: Option<usize>,
    /// 日月调用与令牌上限输入框。
    pub fields: Option<[Field; 4]>,
    /// 记录列表的密钥筛选条件。
    pub filter: Option<usize>,
    /// 查询或保留的天数。
    pub days: u16,
    /// 用于查找调用明细的输入。
    pub search: Option<Field>,
    /// 当前是否等待清理确认。
    pub clear: bool,
}
impl Form {
    /// 读取当前范围的预算值。
    pub fn budget(&self, s: &Settings) -> Budget {
        let c = &self.access.controls;
        self.protect
            .budget
            .and_then(|i| s.keys.get(i))
            .map_or(c.budget, |key| {
                c.keys.get(key.usage_id()).copied().unwrap_or_default()
            })
    }
    /// 定位需要修改的预算条目。
    fn budget_mut(&mut self, s: &Settings) -> &mut Budget {
        let c = &mut self.access.controls;
        if let Some(k) = self.protect.budget.and_then(|i| s.keys.get(i)) {
            c.keys.entry(k.usage_id().into()).or_default()
        } else {
            &mut c.budget
        }
    }
    /// 将各项限额恢复到输入框。
    pub fn limits_input(&self, cx: &App) -> Result<Option<[u64; 4]>> {
        let Some(fields) = &self.protect.fields else {
            return Ok(None);
        };
        let mut values = [0; 4];
        for (i, f) in fields.iter().enumerate() {
            let value = f.read(cx).value();
            let v = value.trim();
            if !v.is_empty() {
                ensure!(
                    v.len() <= 12 && v.bytes().all(|b| b.is_ascii_digit()),
                    "{}请填写不超过 12 位的非负整数",
                    ai::METRICS[i]
                );
                values[i] = v.parse()?;
            }
        }
        Ok(Some(values))
    }
    /// 检查已有数值是否发生变化。
    pub fn edited(&self, s: &Settings, cx: &App) -> bool {
        self.access != s.access
            || match self.limits_input(cx) {
                Ok(Some(v)) => v != self.budget(s).limits,
                Ok(None) => false,
                Err(_) => true,
            }
    }
    /// 将输入同步至未提交的预算配置。
    pub fn sync_budget(&mut self, s: &Settings, cx: &App) -> Result<()> {
        if let Some(values) = self.limits_input(cx)?
            && self.budget(s).limits != values
        {
            self.budget_mut(s).limits = values;
        }
        Ok(())
    }
    /// 载入当前范围的编辑数值。
    pub fn load_inputs(&mut self, s: &Settings, w: &mut Window, cx: &mut Context<Owl>) {
        self.protect.fields = Some(self.budget(s).limits.map(|v| {
            let input = field(
                "不限",
                &if v == 0 { String::new() } else { v.to_string() },
                w,
                cx,
            );
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        }));
    }
    /// 处理隐私和预算选项变化。
    pub fn pick(
        &mut self,
        op: Pick,
        s: &Settings,
        profiles: &Profiles,
        w: &mut Window,
        cx: &mut Context<Owl>,
    ) -> Result<()> {
        use Pick::*;
        match op {
            Privacy(i) => self.protect.owner = i,
            Account(i) => self.protect.account = Some(i),
            Source(src) => {
                self.protect.source = Some(src);
                self.protect.action = 0;
            }
            Action(i) => self.protect.action = i,
            Model(i) => self.protect.model = i,
            Budget(i) => {
                self.sync_budget(s, cx)?;
                self.protect.budget = i;
                self.load_inputs(s, w, cx);
            }
            Warn(n) => self.budget_mut(s).warning = n,
            Overflow(o) => self.budget_mut(s).overflow = o,
            Days(n) => self.access.controls.days = n,
            Filter(i) => self.protect.filter = i,
            Time(t) => self.protect.days = t,
            Clear => self.protect.clear ^= true,
            Confirm => self.protect.clear = false,
            _ => {
                let controls = &mut self.access.controls;
                let key = self
                    .protect
                    .owner
                    .and_then(|i| profiles.accounts.get(i))
                    .map(|a| a.key());
                let p = if let Some(k) = &key {
                    controls.owners.entry(k.clone()).or_default()
                } else {
                    &mut controls.privacy
                };
                match op {
                    Mode(4) => *p = Default::default(),
                    Mode(i) => {
                        p.local = i == 1;
                        p.blocked = i == 3;
                        p.targets = if i == 2 {
                            Some(p.targets.take().unwrap_or_default())
                        } else {
                            None
                        };
                    }
                    Target(i) => {
                        if let Some(c) = s.keys.get(i)
                            && let Some(set) = &mut p.targets
                            && !set.remove(&c.target())
                        {
                            set.insert(c.target());
                        }
                    }
                    Hide(f) => {
                        if !p.hidden.remove(&f) {
                            p.hidden.insert(f);
                        }
                    }
                    Phone => p.mask_phone ^= true,
                    Email => p.mask_email ^= true,
                    _ => (),
                }
                if *p == ai::Privacy::default()
                    && let Some(key) = key
                {
                    controls.owners.remove(&key);
                }
            }
        }
        Ok(())
    }
    /// 在实际执行前预览策略结论。
    pub fn preview(&self, s: &Settings, cx: &App) -> Settings {
        let mut next = s.clone();
        next.access = self.access.clone();
        if let Ok(Some(limits)) = self.limits_input(cx)
            && limits != self.budget(s).limits
        {
            let controls = &mut next.access.controls;
            if let Some(key) = self.protect.budget.and_then(|i| s.keys.get(i)) {
                controls
                    .keys
                    .entry(key.usage_id().into())
                    .or_default()
                    .limits = limits;
            } else {
                controls.budget.limits = limits;
            }
        }
        next
    }
    /// 描述当前限制影响的数据和操作。
    pub fn impact(
        &self,
        old: &Settings,
        cx: &App,
        profiles: &Profiles,
        pending: &[crate::store::approvals::Ticket],
    ) -> String {
        let new = self.preview(old, cx);
        let mut rules = std::collections::BTreeSet::new();
        let mut owners = 0;
        for a in &profiles.accounts {
            let k = a.key();
            if !profiles.can_process(&k) {
                continue;
            }
            let mut affected = false;
            for src in Source::ALL {
                let mut x = old.access.scoped([k.as_str()], src);
                let mut y = new.access.scoped([k.as_str()], src);
                x.controls.days = 0;
                y.controls.days = 0;
                if x == y {
                    continue;
                }
                affected = true;
                for &id in &old.automation.enabled {
                    if matches!(id, RuleId::Retry | RuleId::Confirm)
                        || !old.automation.includes(id, &k)
                    {
                        continue;
                    }
                    let scheduled = matches!(id, RuleId::Daily | RuleId::Weekly);
                    if src
                        != if scheduled {
                            Source::Scheduled
                        } else {
                            Source::Incoming
                        }
                    {
                        continue;
                    }
                    let mut needs = id.needs(false).to_vec();
                    if id == RuleId::Meeting {
                        needs.push(ai::Capability::Attachments);
                    }
                    if id == RuleId::Spam {
                        needs.push(ai::Capability::ProviderJunk);
                    }
                    if id == RuleId::Client {
                        needs.push(ai::Capability::ProviderStar);
                    }
                    if needs.iter().any(|&c| x.decision(c) != y.decision(c))
                        || (needs.contains(&ai::Capability::Analyze)
                            && (x.controls.privacy != y.controls.privacy
                                || x.controls.budget != y.controls.budget
                                || x.controls.keys != y.controls.keys))
                    {
                        rules.insert(id.label());
                    }
                }
            }
            owners += usize::from(affected);
        }
        let invalid = pending
            .iter()
            .filter(|t| t.valid(old) && !t.valid(&new))
            .count();
        let labels = if rules.is_empty() {
            "无".into()
        } else {
            rules.into_iter().collect::<Vec<_>>().join("、")
        };
        format!("保存后影响 {owners} 个邮箱 · 将失效 {invalid} 项审批 · 涉及规则 {labels}")
    }
}
impl Owl {
    /// 从独立计量账本刷新用量。
    pub(super) fn refresh_meter(&self, cx: &mut Context<Self>) {
        let ledger = self.db.ledger();
        let bytes = self.db.log_bytes();
        cx.spawn(async move |this, cx| {
            let (usage, size) = (ledger.await, bytes.await);
            let _ = this.update(cx, |this, cx| {
                if let Ok(Ok(v)) = usage {
                    this.ai.ledger = v;
                }
                if let Ok(Ok(v)) = size {
                    this.ai.log_bytes = v;
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// 按保留期限缩减历史记录。
    pub(super) fn trim_logs(&mut self, cutoff: i64) {
        self.ai.audit.retain(|r| r.time >= cutoff);
        self.ai.stats.logs.retain(|r| r.time >= cutoff);
    }
    /// 清理用户确认的调用明细。
    pub(super) fn clear_records(&mut self, cx: &mut Context<Self>) {
        let rx = self.db.clear_history();
        self.busy = true;
        let now = Local::now().timestamp();
        cx.spawn(async move |this, cx| {
            let ok = matches!(rx.await, Ok(Ok(())));
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if ok {
                    this.trim_logs(now + 1);
                    this.refresh_runs(cx);
                    this.refresh_meter(cx);
                }
                this.ai_message(
                    if ok {
                        "已清除已结束的记录，保留用量及未完成任务"
                    } else {
                        "清除失败，请检查本地存储"
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }
}
