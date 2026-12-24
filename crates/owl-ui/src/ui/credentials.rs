//! Only explicit migration can request an OS grant. A page change discards
//! stale results and stops a batch before another item requests access.
//! @author Andersen
use super::*;
use owl_app::credentials::{self, Item, Status};

/// 凭据页允许发起的操作。
#[derive(Clone, Copy)]
pub(super) enum Operation {
    /// 查看已绑定项目的本机状态。
    Show,
    /// 按用户选择执行迁移。
    Migrate(Option<usize>),
}

/// 凭据安全页的异步状态。
#[derive(Default)]
pub(super) struct Panel {
    /// 用于丢弃过期刷新结果的标记。
    ticket: Arc<()>,
    /// 已配置凭据的非敏感索引。
    pub items: Vec<Item>,
    /// 各条目最近的检查结论。
    pub states: Vec<Status>,
    /// 是否仍在加载本机状态。
    pub loading: bool,
    /// 当前正在处理的条目。
    pub current: Option<usize>,
    /// 需要用户重试的失败位置。
    pub failed: Option<usize>,
    /// 可在页面展示的错误说明。
    pub error: bool,
    /// 本次已完成的迁移进度。
    pub completed: bool,
}

impl Panel {
    /// 挑选仍有迁移或清理需求的条目。
    fn queue(&self, selected: Option<usize>) -> Vec<usize> {
        self.states
            .iter()
            .enumerate()
            .filter_map(|(i, status)| {
                (matches!(status, Status::Pending | Status::Cleanup)
                    && selected.is_none_or(|idx| idx == i))
                .then_some(i)
            })
            .collect()
    }
}

impl Owl {
    /// 按顺序处理选中凭据并重新核对状态。
    pub(super) fn credential_action(
        &mut self,
        op: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(&self.page,Some(Page::Credentials(p)) if p.loading || p.current.is_some()) {
            return;
        }
        let items = credentials::items(&self.profiles, &self.ai.settings.keys);
        let mut queue = Vec::new();
        if let Operation::Migrate(selected) = op {
            let Some(Page::Credentials(panel)) = &self.page else {
                return;
            };
            if panel.items == items && !panel.error {
                queue = panel.queue(selected);
            }
        }
        self.dismiss_assistant(cx);
        self.focus.focus(w, cx);
        let ticket = Arc::new(());
        if let Some(&first) = queue.first()
            && let Some(Page::Credentials(panel)) = &mut self.page
        {
            panel.ticket = ticket.clone();
            panel.current = Some(first);
            panel.failed = None;
            panel.completed = false;
        } else {
            self.page = Some(Page::Credentials(Panel {
                ticket: ticket.clone(),
                items: items.clone(),
                loading: true,
                ..Panel::default()
            }));
        }
        self.status = "凭据安全 · 仅在本机处理".into();
        let rt = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let items = Arc::new(items);
            let mut tasks = queue.into_iter().map(Some).peekable();
            loop {
                let index = tasks.next().flatten();
                let entries = items.clone();
                let result = rt
                    .spawn_blocking(move || {
                        let failed = index.filter(|&i| entries[i].migrate().is_err());
                        credentials::inspect(&entries).map(|states| (states, failed))
                    })
                    .await;
                let next = tasks.peek().copied().flatten();
                let keep_going = this.update(cx, |this, cx| {
                    let Some(Page::Credentials(p)) = &mut this.page else {
                        return false;
                    };
                    if !Arc::ptr_eq(&p.ticket, &ticket) {
                        return false;
                    }
                    p.loading = false;
                    p.current = None;
                    match result {
                        Ok(Ok((states, failed))) => {
                            p.states = states;
                            p.failed = failed;
                            if failed.is_none() {
                                p.current = next;
                                p.completed = index.is_some()
                                    && p.states.iter().all(|s| *s == Status::Encrypted);
                            }
                        }
                        _ => p.error = true,
                    }
                    cx.notify();
                    p.current.is_some()
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, Status};
    /// 跳过已完成或无效的凭据索引。
    #[test]
    fn migration_never_touches_completed_or_invalid_items() {
        let p = Panel {
            states: vec![
                Status::Encrypted,
                Status::Pending,
                Status::Invalid,
                Status::Cleanup,
            ],
            ..Panel::default()
        };
        assert_eq!(p.queue(None), [1, 3]);
        assert_eq!(p.queue(Some(3)), [3]);
        assert!(p.queue(Some(0)).is_empty());
        assert!(p.queue(Some(5)).is_empty());
        assert!(Panel::default().queue(None).is_empty());
    }
}
