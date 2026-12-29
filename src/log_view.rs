//! What the log drawer and the diagnostics page show of the log.

use crate::instance::InstanceId;
use crate::logging::{CAPACITY, LogLine, Severity};
use rune::TextEdit;
use std::collections::{HashSet, VecDeque};

pub struct LogView {
    lines: VecDeque<LogLine>,
    /// Indices into `lines` that pass the filters, oldest first.
    shown: Vec<usize>,
    /// Goes up whenever `shown` changes, so lists know when to look again.
    version: u64,
    hidden: Vec<Severity>,
    /// Only lines about the checked clients.
    pub checked_only: bool,
    pub search: TextEdit,
    /// Keep the newest line in view.
    pub follow: bool,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            shown: Vec::new(),
            version: 0,
            hidden: Vec::new(),
            checked_only: false,
            search: TextEdit::default(),
            follow: true,
        }
    }
}

impl LogView {
    pub fn add(&mut self, lines: Vec<LogLine>, checked: &HashSet<InstanceId>) {
        self.lines.extend(lines);
        let extra = self.lines.len().saturating_sub(CAPACITY);
        self.lines.drain(..extra);
        self.update(checked);
    }

    /// Applies the filters again. Call it after `search`, `checked_only` or the checked rows
    /// changed.
    pub fn update(&mut self, checked: &HashSet<InstanceId>) {
        let search = self.search.text.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let scoped = self.checked_only && !checked.is_empty();
        self.shown = (0..self.lines.len())
            .filter(|&i| {
                let line = &self.lines[i];
                !self.hidden.contains(&line.severity)
                    && (!scoped || line.instance.is_some_and(|id| checked.contains(&id)))
                    && (words.is_empty() || {
                        let text = line.text.to_lowercase();
                        words.iter().all(|word| text.contains(word))
                    })
            })
            .collect();
        self.version += 1;
    }

    pub fn shown_len(&self) -> usize {
        self.shown.len()
    }

    pub fn shown(&self, index: usize) -> Option<&LogLine> {
        self.lines.get(*self.shown.get(index)?)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn last(&self) -> Option<&LogLine> {
        self.lines.back()
    }

    /// The newest warning or error, or else the newest line.
    pub fn last_notable(&self) -> Option<&LogLine> {
        self.lines
            .iter()
            .rev()
            .find(|line| line.severity != Severity::Info)
            .or(self.lines.back())
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.lines
            .iter()
            .filter(|line| line.severity == severity)
            .count()
    }

    pub fn shows(&self, severity: Severity) -> bool {
        !self.hidden.contains(&severity)
    }

    pub fn toggle(&mut self, severity: Severity, checked: &HashSet<InstanceId>) {
        if self.shows(severity) {
            self.hidden.push(severity);
        } else {
            self.hidden.retain(|hidden| *hidden != severity);
        }
        self.update(checked);
    }

    /// Empties the list. The worker keeps its own copy for diagnostic reports.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.shown.clear();
        self.version += 1;
    }

    /// The shown lines, ready for the clipboard.
    pub fn copy_text(&self) -> String {
        let mut text = String::new();
        for line in (0..self.shown.len()).filter_map(|i| self.shown(i)) {
            text.push_str(&format!(
                "{} {:5} {}\r\n",
                line.at.format("%H:%M:%S%.3f"),
                line.severity.label(),
                line.text
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    fn line(seq: u64, severity: Severity, instance: Option<InstanceId>, text: &str) -> LogLine {
        LogLine {
            seq,
            at: Local::now(),
            severity,
            instance,
            text: text.into(),
        }
    }

    fn log() -> LogView {
        let mut log = LogView::default();
        log.add(
            vec![
                line(1, Severity::Info, None, "Holding the Roblox lock"),
                line(2, Severity::Info, Some(1), "Main is running"),
                line(
                    3,
                    Severity::Error,
                    Some(2),
                    "Alt closed before its window opened",
                ),
                line(4, Severity::Info, Some(1), "Main closed"),
            ],
            &HashSet::new(),
        );
        log
    }

    fn shown(log: &LogView) -> Vec<u64> {
        (0..log.shown_len())
            .filter_map(|i| log.shown(i))
            .map(|line| line.seq)
            .collect()
    }

    #[test]
    fn severity_scope_and_search_narrow_the_list_together() {
        let mut log = log();
        let none = HashSet::new();
        assert_eq!(shown(&log), [1, 2, 3, 4]);
        log.toggle(Severity::Info, &none);
        assert_eq!(shown(&log), [3]);
        log.toggle(Severity::Info, &none);

        log.checked_only = true;
        log.update(&none);
        assert_eq!(shown(&log).len(), 4, "nothing checked means every client");
        let checked = HashSet::from([1]);
        log.update(&checked);
        assert_eq!(shown(&log), [2, 4]);
        log.search = TextEdit::new("CLOSED");
        log.update(&checked);
        assert_eq!(shown(&log), [4]);
        assert!(log.copy_text().contains("INFO  Main closed\r\n"));
        assert_eq!(log.copy_text().lines().count(), 1, "copies what is shown");
    }

    #[test]
    fn the_last_problem_outranks_newer_chatter() {
        let mut log = log();
        assert_eq!(log.last().map(|line| line.seq), Some(4));
        assert_eq!(log.last_notable().map(|line| line.seq), Some(3));
        assert_eq!(log.count(Severity::Error), 1);
        log.clear();
        assert!(log.is_empty() && log.last_notable().is_none());
    }

    #[test]
    fn the_list_stays_bounded() {
        let mut log = LogView::default();
        let many = (0..CAPACITY as u64 + 50)
            .map(|seq| line(seq, Severity::Info, None, "x"))
            .collect();
        log.add(many, &HashSet::new());
        assert_eq!(log.shown_len(), CAPACITY);
        assert_eq!(log.shown(0).map(|line| line.seq), Some(50));
    }
}
