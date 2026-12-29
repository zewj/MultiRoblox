//! Short messages in the corner. Good news leaves by itself, errors wait to be dealt with.

use crate::backend::Notice;

const STAYS: f64 = 4.0;
/// Warnings take longer to read.
const WARNING_STAYS: f64 = 8.0;
const MOST: usize = 4;

pub type ToastId = u64;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Timer {
    Forever,
    Until(f64),
    /// The pointer rests on it.
    Paused {
        left: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: ToastId,
    pub notice: Notice,
    timer: Timer,
}

/// Oldest first.
#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    last: ToastId,
}

impl Toasts {
    pub fn list(&self) -> &[Toast] {
        &self.list
    }

    pub fn push(&mut self, notice: Notice, now: f64) {
        // The same message again replaces the old one instead of piling up.
        self.list.retain(|toast| toast.notice != notice);
        self.last += 1;
        let timer = match notice {
            Notice::Done(_) => Timer::Until(now + STAYS),
            Notice::Warning(_) => Timer::Until(now + WARNING_STAYS),
            Notice::Error(_) => Timer::Forever,
        };
        self.list.push(Toast {
            id: self.last,
            notice,
            timer,
        });
        while self.list.len() > MOST {
            // Errors are the ones worth keeping.
            let oldest = self
                .list
                .iter()
                .position(|toast| toast.timer != Timer::Forever)
                .unwrap_or(0);
            self.list.remove(oldest);
        }
    }

    pub fn dismiss(&mut self, id: ToastId) {
        self.list.retain(|toast| toast.id != id);
    }

    pub fn hover(&mut self, id: ToastId, over: bool, now: f64) {
        let Some(toast) = self.list.iter_mut().find(|toast| toast.id == id) else {
            return;
        };
        toast.timer = match (toast.timer, over) {
            (Timer::Until(due), true) => Timer::Paused {
                left: (due - now).max(0.0),
            },
            // Long enough to read on after the pointer left.
            (Timer::Paused { left }, false) => Timer::Until(now + left.max(1.0)),
            (timer, _) => timer,
        };
    }

    /// Drops what has had its time. Returns whether anything left.
    pub fn expire(&mut self, now: f64) -> bool {
        let before = self.list.len();
        self.list
            .retain(|toast| !matches!(toast.timer, Timer::Until(due) if due <= now));
        self.list.len() != before
    }

    /// When the next one is due to leave.
    pub fn next_due(&self) -> Option<f64> {
        self.list
            .iter()
            .filter_map(|toast| match toast.timer {
                Timer::Until(due) => Some(due),
                Timer::Forever | Timer::Paused { .. } => None,
            })
            .min_by(f64::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::BackendError;

    fn done(text: &str) -> Notice {
        Notice::Done(text.into())
    }

    fn error() -> Notice {
        Notice::Error(BackendError::ProcessGone.info(None))
    }

    #[test]
    fn good_news_leaves_after_four_seconds_and_errors_stay() {
        let mut toasts = Toasts::default();
        toasts.push(done("Saved"), 10.0);
        toasts.push(error(), 10.0);
        assert_eq!(toasts.next_due(), Some(14.0));
        assert!(!toasts.expire(13.9));
        assert!(toasts.expire(14.0));
        assert_eq!(toasts.list().len(), 1);
        assert_eq!(toasts.next_due(), None);
        assert!(!toasts.expire(9999.0));
        let id = toasts.list()[0].id;
        toasts.dismiss(id);
        assert!(toasts.list().is_empty());
    }

    #[test]
    fn hovering_stops_the_clock() {
        let mut toasts = Toasts::default();
        toasts.push(done("Saved"), 0.0);
        let id = toasts.list()[0].id;
        toasts.hover(id, true, 1.0);
        assert!(!toasts.expire(100.0));
        toasts.hover(id, false, 100.0);
        assert_eq!(
            toasts.next_due(),
            Some(103.0),
            "the three seconds it had left"
        );
        toasts.hover(id, true, 102.9);
        toasts.hover(id, false, 200.0);
        assert_eq!(toasts.next_due(), Some(201.0), "never gone in a blink");
    }

    #[test]
    fn repeats_replace_and_errors_outlast_a_flood() {
        let mut toasts = Toasts::default();
        toasts.push(error(), 0.0);
        toasts.push(error(), 1.0);
        assert_eq!(toasts.list().len(), 1);
        for n in 0..10 {
            toasts.push(done(&format!("Closed {n}")), 2.0);
        }
        assert_eq!(toasts.list().len(), MOST);
        assert_eq!(toasts.list()[0].notice, error());
    }
}
