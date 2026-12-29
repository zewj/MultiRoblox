//! Short messages in the corner. Errors wait to be dealt with, the others leave by themselves.

use crate::backend::Notice;
use crate::error::{ErrorInfo, Recovery};
use crate::state::Ui;
use rune::{CopyError, Tx};

const STAYS: f64 = 4.0;
const MOST: usize = 4;

pub type ToastId = u64;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Timer {
    Forever,
    Until(f64),
    Held { left: f64 },
}

/// What shows that someone is still reading a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    Pointer,
    Keyboard,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: ToastId,
    pub notice: Notice,
    timer: Timer,
    pointer_inside: bool,
    focus_inside: bool,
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
            Notice::Done(_) | Notice::Warning(_) => Timer::Until(now + STAYS),
            Notice::Error(_) => Timer::Forever,
        };
        self.list.push(Toast {
            id: self.last,
            notice,
            timer,
            pointer_inside: false,
            focus_inside: false,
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

    /// Something is being done about these, whichever button started it.
    pub fn resolve(&mut self, recovery: Recovery) {
        self.list.retain(|toast| {
            !matches!(&toast.notice, Notice::Error(error) if error.recovery == Some(recovery))
        });
    }

    /// Errors whose trouble is over go like the other messages do.
    pub fn settle(&mut self, is_over: impl Fn(Recovery) -> bool, now: f64) {
        for toast in &mut self.list {
            if let (Timer::Forever, Notice::Error(error)) = (toast.timer, &toast.notice)
                && error.recovery.is_some_and(&is_over)
            {
                toast.timer = Timer::Until(now);
            }
        }
    }

    pub fn read_by(&mut self, reader: Reader, id: ToastId, inside: bool) {
        let Some(toast) = self.list.iter_mut().find(|toast| toast.id == id) else {
            return;
        };
        match reader {
            Reader::Pointer => toast.pointer_inside = inside,
            Reader::Keyboard => toast.focus_inside = inside,
        }
    }

    /// Drops what has had its time. Returns whether anything left.
    ///
    /// While one message is being read, the clock stands still for all of them: when another
    /// leaves, the stack closes up, and a different button would end up under the pointer.
    pub fn expire(&mut self, now: f64) -> bool {
        let reading = self
            .list
            .iter()
            .any(|toast| toast.pointer_inside || toast.focus_inside);
        for toast in &mut self.list {
            toast.timer = match (toast.timer, reading) {
                (Timer::Until(due), true) => Timer::Held {
                    left: (due - now).max(0.0),
                },
                // Long enough to finish the sentence.
                (Timer::Held { left }, false) => Timer::Until(now + left.max(1.0)),
                (timer, _) => timer,
            };
        }
        let before = self.list.len();
        self.list
            .retain(|toast| !matches!(toast.timer, Timer::Until(due) if due <= now));
        self.list.len() != before
    }

    /// Gives every message its full time again, for when someone can see them at last.
    pub fn restart(&mut self, now: f64) {
        for toast in &mut self.list {
            toast.timer = match toast.timer {
                Timer::Forever => Timer::Forever,
                Timer::Until(_) | Timer::Held { .. } => Timer::Until(now + STAYS),
            };
        }
    }

    /// When the next one is due to leave.
    pub fn next_due(&self) -> Option<f64> {
        self.list
            .iter()
            .filter_map(|toast| match toast.timer {
                Timer::Until(due) => Some(due),
                Timer::Forever | Timer::Held { .. } => None,
            })
            .min_by(f64::total_cmp)
    }
}

/// Puts `words` on the clipboard and says whether that worked.
pub fn copy(what: &str, words: &str, tx: &mut Tx) {
    let what = what.to_owned();
    tx.copy_then(words, move |s: &mut Ui, copied, tx| {
        let notice = match copied {
            Ok(()) => Notice::Done(format!("Copied the {what}")),
            // A later copy took its place, and that one answers for itself.
            Err(CopyError::Superseded) => return,
            Err(error) => Notice::Error(ErrorInfo {
                summary: format!("Couldn't copy the {what}"),
                cause: "Another program may be using the clipboard. Try again in a moment.".into(),
                code: error.to_string(),
                recovery: None,
            }),
        };
        s.toasts.push(notice, tx.clock());
    });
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
    fn all_but_errors_leave_after_four_seconds() {
        let mut toasts = Toasts::default();
        toasts.push(done("Saved"), 10.0);
        toasts.push(Notice::Warning("2 of 3 clients started".into()), 10.0);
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
    fn a_new_window_gives_every_message_its_full_time() {
        let mut toasts = Toasts::default();
        toasts.push(error(), 0.0);
        toasts.push(done("Saved"), 0.0);
        toasts.restart(3600.0);
        assert_eq!(toasts.next_due(), Some(3604.0));
        assert!(!toasts.expire(3603.9));
        assert!(toasts.expire(3604.0));
        assert_eq!(toasts.list().len(), 1, "errors stay anyway");
    }

    #[test]
    fn reading_stops_the_clock() {
        let mut toasts = Toasts::default();
        toasts.push(done("Saved"), 0.0);
        let id = toasts.list()[0].id;
        let mut inside = |inside, now| {
            toasts.read_by(Reader::Pointer, id, inside);
            assert!(!toasts.expire(now));
            toasts.next_due()
        };
        assert_eq!(inside(true, 1.0), None);
        assert_eq!(inside(false, 99.0), Some(102.0), "the three seconds left");
        assert_eq!(inside(true, 101.9), None);
        assert_eq!(inside(false, 200.0), Some(201.0), "never gone in a blink");
    }

    #[test]
    fn it_stands_still_for_all_while_one_is_read() {
        let mut toasts = Toasts::default();
        toasts.push(error(), 0.0);
        toasts.push(done("Saved"), 0.0);
        let read = toasts.list()[0].id;
        toasts.read_by(Reader::Pointer, read, true);
        toasts.expire(1.0);
        toasts.push(done("Copied"), 2.0);
        toasts.expire(2.0);
        assert!(!toasts.expire(50.0));
        assert_eq!(toasts.list().len(), 3);
        toasts.dismiss(read);
        assert!(!toasts.expire(60.0));
        assert_eq!(toasts.next_due(), Some(63.0));
        assert!(toasts.expire(64.0));
        assert!(toasts.list().is_empty());
    }

    #[test]
    fn the_clock_waits_for_both_readers() {
        let mut toasts = Toasts::default();
        toasts.push(done("Saved"), 0.0);
        let id = toasts.list()[0].id;
        toasts.read_by(Reader::Keyboard, id, true);
        toasts.read_by(Reader::Pointer, id, true);
        toasts.expire(1.0);
        toasts.read_by(Reader::Pointer, id, false);
        toasts.expire(3.0);
        assert_eq!(toasts.next_due(), None, "the focus is still in there");
        toasts.read_by(Reader::Keyboard, id, false);
        toasts.expire(9.0);
        assert_eq!(toasts.next_due(), Some(12.0));
    }

    #[test]
    fn a_recovery_settles_every_error_it_is_for() {
        let mut toasts = Toasts::default();
        let failed = |id| {
            let error = BackendError::NoWindow { seconds: 60 };
            Notice::Error(error.info(Some(Recovery::Relaunch(id))))
        };
        toasts.push(failed(1), 0.0);
        toasts.push(failed(2), 0.0);
        toasts.push(error(), 0.0);
        toasts.resolve(Recovery::Relaunch(1));
        let left: Vec<&Notice> = toasts.list().iter().map(|toast| &toast.notice).collect();
        assert_eq!(left, [&failed(2), &error()]);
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
