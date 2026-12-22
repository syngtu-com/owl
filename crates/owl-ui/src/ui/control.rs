//! Unsaved permission edits live on the settings form. Simulations only inspect metadata.
use super::assistant::Form;
use super::*;
use crate::ai::{self, Budget, Overflow, RuleId, Settings, Source};
use anyhow::{Result, ensure};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Privacy(Option<usize>),
    Mode(usize),
    Target(usize),
    Hide(ai::Field),
    Phone,
    Email,
    Account(usize),
    Source(Source),
    Action(usize),
    Model(Option<usize>),
    Budget(Option<usize>),
    Overflow(Overflow),
    Warn(u8),
    Days(u16),
    Filter(Option<usize>),
    Time(u16),
    Clear,
    Confirm,
}
#[derive(Default)]
pub(super) struct Controls {
    pub owner: Option<usize>,
    pub account: Option<usize>,
    pub source: Option<Source>,
    pub action: usize,
    pub model: Option<usize>,
    pub budget: Option<usize>,
    pub fields: Option<[Field; 4]>,
    pub filter: Option<usize>,
    pub days: u16,
    pub search: Option<Field>,
    pub clear: bool,
}
impl Form {
    pub fn budget(&self, s: &Settings) -> Budget {
        let c = &self.access.controls;
        self.protect
            .budget
            .and_then(|i| s.keys.get(i))
            .map_or(c.budget, |key| {
                c.keys.get(key.usage_id()).copied().unwrap_or_default()
            })
    }
    fn budget_mut(&mut self, s: &Settings) -> &mut Budget {
        let c = &mut self.access.controls;
        if let Some(k) = self.protect.budget.and_then(|i| s.keys.get(i)) {
            c.keys.entry(k.usage_id().into()).or_default()
        } else {
            &mut c.budget
        }
    }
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
    pub fn edited(&self, s: &Settings, cx: &App) -> bool {
        self.access != s.access
            || match self.limits_input(cx) {
                Ok(Some(v)) => v != self.budget(s).limits,
                Ok(None) => false,
                Err(_) => true,
            }
    }
    pub fn sync_budget(&mut self, s: &Settings, cx: &App) -> Result<()> {
        if let Some(values) = self.limits_input(cx)?
            && self.budget(s).limits != values
        {
            self.budget_mut(s).limits = values;
        }
        Ok(())
    }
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
    pub(super) fn trim_logs(&mut self, cutoff: i64) {
        self.ai.audit.retain(|r| r.time >= cutoff);
        self.ai.stats.logs.retain(|r| r.time >= cutoff);
    }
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
