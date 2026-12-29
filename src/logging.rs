//! An in-memory log that `tracing` writes to. Lines are redacted before they are kept.

use crate::instance::InstanceId;
use crate::redact;
use chrono::{DateTime, Local};
use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

pub const CAPACITY: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    Info,
    Warn,
    Error,
}

impl Severity {
    pub const ALL: [Severity; 3] = [Severity::Info, Severity::Warn, Severity::Error];

    pub fn label(self) -> &'static str {
        match self {
            Severity::Info => "INFO",
            Severity::Warn => "WARN",
            Severity::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    /// Counts up from 1 and is never reused.
    pub seq: u64,
    pub at: DateTime<Local>,
    pub severity: Severity,
    pub instance: Option<InstanceId>,
    pub text: Arc<str>,
}

#[derive(Default)]
struct Ring {
    lines: VecDeque<LogLine>,
    last: u64,
}

/// Cloning gives another handle to the same log.
#[derive(Clone, Default)]
pub struct LogRing(Arc<Mutex<Ring>>);

impl LogRing {
    fn ring(&self) -> MutexGuard<'_, Ring> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, severity: Severity, instance: Option<InstanceId>, text: &str) {
        let text = redact::line(text).as_ref().into();
        let mut ring = self.ring();
        ring.last += 1;
        let line = LogLine {
            seq: ring.last,
            at: Local::now(),
            severity,
            instance,
            text,
        };
        if ring.lines.len() == CAPACITY {
            ring.lines.pop_front();
        }
        ring.lines.push_back(line);
    }

    /// Lines written after `seq`, oldest first.
    pub fn since(&self, seq: u64) -> Vec<LogLine> {
        let ring = self.ring();
        let start = ring.lines.partition_point(|line| line.seq <= seq);
        ring.lines.range(start..).cloned().collect()
    }
}

#[derive(Default)]
struct Message {
    text: String,
    instance: Option<InstanceId>,
}

impl Visit for Message {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "instance" {
            self.instance = Some(value);
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = if field.name() == "message" {
            write!(self.text, "{value:?}")
        } else {
            write!(self.text, " {}={value:?}", field.name())
        };
    }
}

impl Subscriber for LogRing {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        // The framework's own chatter isn't about the user's clients.
        *metadata.level() <= Level::INFO && metadata.target().starts_with(env!("CARGO_CRATE_NAME"))
    }

    fn event(&self, event: &Event<'_>) {
        let mut message = Message::default();
        event.record(&mut message);
        let severity = match *event.metadata().level() {
            Level::ERROR => Severity::Error,
            Level::WARN => Severity::Warn,
            _ => Severity::Info,
        };
        self.push(severity, message.instance, &message.text);
    }

    // Nothing here opens spans, so one id for all of them is enough.
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_severity_instance_and_redacted_text() {
        let log = LogRing::default();
        tracing::subscriber::with_default(log.clone(), || {
            tracing::info!(instance = 7u64, "Opened roblox://placeId=1&linkCode=55");
            tracing::warn!("Careful");
            tracing::error!("Broken");
            tracing::debug!("Too detailed");
        });
        let lines = log.since(0);
        let seen: Vec<_> = lines
            .iter()
            .map(|line| (line.severity, line.instance, &*line.text))
            .collect();
        assert_eq!(
            seen,
            [
                (
                    Severity::Info,
                    Some(7),
                    "Opened roblox://placeId=1&linkCode=[redacted]"
                ),
                (Severity::Warn, None, "Careful"),
                (Severity::Error, None, "Broken"),
            ]
        );
    }

    #[test]
    fn other_crates_are_ignored() {
        let log = LogRing::default();
        tracing::subscriber::with_default(log.clone(), || {
            tracing::error!(target: "rune::frame", "not ours");
        });
        assert!(log.since(0).is_empty());
    }

    #[test]
    fn keeps_the_newest_lines_and_hands_out_only_what_is_new() {
        let log = LogRing::default();
        for n in 0..CAPACITY + 5 {
            log.push(Severity::Info, None, &format!("line {n}"));
        }
        let lines = log.since(0);
        assert_eq!(lines.len(), CAPACITY);
        assert_eq!(&*lines[0].text, "line 5");
        let last = lines.last().unwrap().seq;
        assert!(log.since(last).is_empty());
        log.push(Severity::Info, None, "one more");
        assert_eq!(log.since(last).len(), 1);
    }
}
