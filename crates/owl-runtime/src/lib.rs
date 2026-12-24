//! 进程内串行任务调度。持久化由调用方提供，队列不持有 UI 或数据库。
//! @author Andersen
use std::collections::{HashSet, VecDeque};
use std::hash::Hash;

/// 单次串行任务运行的队列状态。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Run(u64);

/// 同一批中等待和执行中的任务都参与去重。旧批次不能消费新任务。
pub struct Queue<T> {
    /// 等待执行的有序任务。
    ready: VecDeque<T>,
    /// 用于去重的任务标识。
    known: HashSet<T>,
    /// 当前正在处理的任务。
    active: Option<T>,
    /// 区分取消前后的批次代号。
    generation: u64,
    /// 是否已有工作线程处理队列。
    running: bool,
}

impl<T> Default for Queue<T> {
    /// 初始化空闲队列。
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
    /// 添加尚未入队的任务。
    pub fn push(&mut self, item: T) -> bool {
        if !self.known.insert(item.clone()) {
            return false;
        }
        self.ready.push_back(item);
        true
    }
    /// 在空闲时取得执行资格。
    pub fn start(&mut self) -> Option<Run> {
        if self.running || self.ready.is_empty() {
            return None;
        }
        self.running = true;
        Some(Run(self.generation))
    }
    /// 判断是否已启动执行。
    pub fn running(&self) -> bool {
        self.running
    }
    /// 判断回调是否属于当前批次。
    pub fn current(&self, run: Run) -> bool {
        self.running && run.0 == self.generation
    }
    /// 统计尚未执行的任务。
    pub fn waiting(&self) -> usize {
        self.ready.len()
    }
    /// 处理当前完成事件并选择下一任务。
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
    /// 取消本轮并使旧完成事件失效。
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
    /// 验证单一执行者与跨批次隔离。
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
