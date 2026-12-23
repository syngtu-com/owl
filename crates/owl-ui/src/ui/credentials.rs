//! Only explicit migration can request an OS grant. A page change discards
//! stale results and stops a batch before another item requests access.
use super::*;
use owl_app::credentials::{self, Item, Status};

#[derive(Clone, Copy)]
pub(super) enum Operation {
    Show,
    Migrate(Option<usize>),
}

#[derive(Default)]
pub(super) struct Panel {
    ticket: Arc<()>,
    pub items: Vec<Item>,
    pub states: Vec<Status>,
    pub loading: bool,
    pub current: Option<usize>,
    pub failed: Option<usize>,
    pub error: bool,
    pub completed: bool,
    pub tip: Option<usize>,
}

impl Panel {
    pub fn toggle_tip(&mut self, index: usize) {
        self.tip = (self.tip != Some(index)).then_some(index);
    }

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
    #[test]
    fn tips_toggle_independently_of_pending_operations() {
        let mut p = Panel {
            states: vec![Status::Pending],
            current: Some(0),
            ..Panel::default()
        };
        assert!(p.tip.is_none());
        p.toggle_tip(1);
        assert_eq!(p.tip, Some(1));
        p.toggle_tip(2);
        assert_eq!(p.tip, Some(2));
        p.toggle_tip(2);
        assert!(p.tip.is_none());
        assert_eq!(p.current, Some(0));
        assert_eq!(p.queue(None), [0]);
    }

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
