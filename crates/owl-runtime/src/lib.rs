//! 进程内串行任务调度。持久化由调用方提供，队列不持有 UI 或数据库。
use std::collections::{HashSet, VecDeque};
use std::hash::Hash;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Run(u64);

/// 同一批中等待和执行中的任务都参与去重。旧批次不能消费新任务。
pub struct Queue<T> {
    ready: VecDeque<T>,
    known: HashSet<T>,
    active: Option<T>,
    generation: u64,
    running: bool,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            ready: VecDeque::new(),
            known: HashSet::new(),
            active: None,
            generation: 0,
            running: false,
        }
    }
}

impl<T: Eq + Hash + Clone> Queue<T> {
    pub fn push(&mut self, item: T) -> bool {
        if !self.known.insert(item.clone()) {
            return false;
        }
        self.ready.push_back(item);
        true
    }
    pub fn start(&mut self) -> Option<Run> {
        if self.running || self.ready.is_empty() {
            return None;
        }
        self.running = true;
        Some(Run(self.generation))
    }
    pub fn running(&self) -> bool {
        self.running
    }
    pub fn current(&self, run: Run) -> bool {
        self.running && run.0 == self.generation
    }
    pub fn waiting(&self) -> usize {
        self.ready.len()
    }
    pub fn advance(&mut self, run: Run) -> Option<T> {
        if !self.current(run) {
            return None;
        }
        if let Some(done) = self.active.take() {
            self.known.remove(&done);
        }
        self.active = self.ready.pop_front();
        self.active.clone()
    }
    pub fn cancel(&mut self) {
        self.ready.clear();
        self.known.clear();
        self.active = None;
        self.running = false;
        self.generation = self.generation.wrapping_add(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_worker_and_stale_completion_cannot_consume_next_run() {
        let mut q = Queue::default();
        assert!(q.start().is_none());
        assert!(q.push("a") && !q.push("a"));
        let old = q.start().unwrap();
        assert_eq!(q.advance(old), Some("a"));
        assert!(!q.push("a"));
        assert!(q.push("b") && q.start().is_none());
        assert_eq!(q.waiting(), 1);
        q.cancel();
        assert!(q.push("c"));
        let new = q.start().unwrap();
        assert_eq!(q.advance(old), None);
        assert_eq!(q.advance(new), Some("c"));
        assert_eq!(q.advance(new), None);
    }
}
