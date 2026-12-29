//! Decides which launch goes next and when, without knowing how a launch works.

use crate::instance::InstanceId;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set from the interface, so a cancel counts even while the worker is busy in a Windows call.
#[derive(Clone, Debug, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn raise(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_raised(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn lower(&self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    id: InstanceId,
    /// Waits for "Start queue".
    held: bool,
}

#[derive(Debug, Default)]
pub struct LaunchQueue {
    waiting: VecDeque<Entry>,
    not_before: Duration,
}

impl LaunchQueue {
    pub fn push(&mut self, id: InstanceId, held: bool) {
        self.waiting.push_back(Entry { id, held });
    }

    /// Lets everything that was waiting for "Start queue" go.
    pub fn start(&mut self) {
        for entry in &mut self.waiting {
            entry.held = false;
        }
    }

    /// The next launch, if its time has come.
    pub fn take_turn(&mut self, now: Duration) -> Option<InstanceId> {
        if now < self.not_before {
            return None;
        }
        let at = self.waiting.iter().position(|entry| !entry.held)?;
        self.waiting.remove(at).map(|entry| entry.id)
    }

    /// A launch started, so the next one waits this long.
    pub fn spawned(&mut self, now: Duration, stagger: Duration) {
        self.not_before = now + stagger;
    }

    pub fn remove(&mut self, id: InstanceId) {
        self.waiting.retain(|entry| entry.id != id);
    }

    /// Empties the queue and says what was in it.
    pub fn cancel(&mut self) -> Vec<InstanceId> {
        self.not_before = Duration::ZERO;
        self.waiting.drain(..).map(|entry| entry.id).collect()
    }

    /// When something may start, or `None` while there is nothing to start.
    pub fn next_due(&self) -> Option<Duration> {
        self.waiting
            .iter()
            .any(|entry| !entry.held)
            .then_some(self.not_before)
    }

    pub fn held(&self) -> usize {
        self.waiting.iter().filter(|entry| entry.held).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn queue(entries: &[(InstanceId, bool)]) -> LaunchQueue {
        let mut queue = LaunchQueue::default();
        for &(id, held) in entries {
            queue.push(id, held);
        }
        queue
    }

    #[test]
    fn launches_go_in_order_and_keep_their_distance() {
        let mut q = queue(&[(1, false), (2, false), (3, false)]);
        assert_eq!(q.take_turn(ms(0)), Some(1));
        q.spawned(ms(0), ms(2000));
        assert_eq!(q.take_turn(ms(1999)), None);
        assert_eq!(q.next_due(), Some(ms(2000)));
        assert_eq!(q.take_turn(ms(2000)), Some(2));
        q.spawned(ms(2000), ms(500));
        assert_eq!(q.take_turn(ms(2499)), None);
        assert_eq!(q.take_turn(ms(2500)), Some(3));
        assert!(q.waiting.is_empty());
        assert_eq!(q.next_due(), None);
    }

    #[test]
    fn a_launch_that_never_spawned_doesnt_delay_the_next() {
        let mut q = queue(&[(1, false), (2, false)]);
        assert_eq!(q.take_turn(ms(0)), Some(1));
        assert_eq!(q.take_turn(ms(1)), Some(2));
    }

    #[test]
    fn held_entries_wait_for_start_and_dont_block_others() {
        let mut q = queue(&[(1, true), (2, true)]);
        assert_eq!(
            (q.take_turn(ms(0)), q.next_due(), q.held()),
            (None, None, 2)
        );
        q.push(3, false);
        assert_eq!(q.take_turn(ms(0)), Some(3));
        q.start();
        assert_eq!(q.held(), 0);
        assert_eq!(q.take_turn(ms(0)), Some(1));
    }

    #[test]
    fn cancelling_returns_what_was_waiting_and_clears_the_delay() {
        let mut q = queue(&[(1, false), (2, false), (3, true)]);
        assert_eq!(q.take_turn(ms(0)), Some(1));
        q.spawned(ms(0), ms(9000));
        assert_eq!(q.cancel(), [2, 3]);
        assert!(q.waiting.is_empty());
        q.push(4, false);
        assert_eq!(q.take_turn(ms(1)), Some(4));
    }

    #[test]
    fn the_cancel_flag_is_shared() {
        let flag = CancelFlag::default();
        let other = flag.clone();
        other.raise();
        assert!(flag.is_raised());
        flag.lower();
        assert!(!other.is_raised());
    }
}
