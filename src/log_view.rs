//! What the log drawer and the diagnostics page show of the log.

use crate::instance::InstanceId;
use crate::logging::{CAPACITY, LogLine, Severity};
use rune::TextEdit;
use std::collections::{HashSet, VecDeque};

/// How the time of a line is written.
pub const TIME: &str = "%H:%M:%S%.3f";

pub struct LogView {
    lines: VecDeque<LogLine>,
    /// How many of them have each severity, in the order of `Severity::ALL`.
    counts: [usize; Severity::ALL.len()],
    /// Indices into `lines` that pass the filters, oldest first.
    shown: Vec<usize>,
    /// Goes up whenever `shown` changes, so lists know when to look again.
    version: u64,
    hidden: Vec<Severity>,
    /// Only lines about the checked clients.
    pub checked_only: bool,
    pub search: TextEdit,
    /// The list stands at its newest line and stays there as more arrive.
    pub follow: bool,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            counts: [0; Severity::ALL.len()],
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
        self.counts = Severity::ALL.map(|severity| {
            let matching = self.lines.iter().filter(|line| line.severity == severity);
            matching.count()
        });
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

    pub fn len(&self) -> usize {
        self.lines.len()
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
        self.counts[severity as usize]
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

    /// Takes every filter off.
    pub fn show_all(&mut self) {
        self.hidden.clear();
        self.checked_only = false;
        self.search = TextEdit::default();
        self.update(&HashSet::new());
    }

    /// Empties the list. The worker keeps its own copy for diagnostic reports.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.counts = Default::default();
        self.shown.clear();
        self.version += 1;
    }

    /// The shown lines, ready for the clipboard.
    pub fn copy_text(&self) -> String {
        let mut text = String::new();
        for line in (0..self.shown.len()).filter_map(|i| self.shown(i)) {
            text.push_str(&format!(
                "{} {:5} {}\r\n",
                line.at.format(TIME),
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
        let log = log();
        assert_eq!(log.last().map(|line| line.seq), Some(4));
        assert_eq!(log.last_notable().map(|line| line.seq), Some(3));
    }

    #[test]
    fn counts_cover_every_line_whatever_the_filters_hide() {
        let mut log = log();
        log.toggle(Severity::Error, &HashSet::new());
        assert_eq!(Severity::ALL.map(|severity| log.count(severity)), [3, 0, 1]);
        log.clear();
        assert_eq!(Severity::ALL.map(|severity| log.count(severity)), [0; 3]);
        assert!(log.is_empty() && log.last_notable().is_none());
    }

    #[test]
    fn taking_the_filters_off_shows_every_line() {
        let mut log = log();
        log.toggle(Severity::Info, &HashSet::new());
        log.checked_only = true;
        log.search = TextEdit::new("nothing says this");
        log.update(&HashSet::from([1]));
        assert_eq!(shown(&log), [0; 0]);
        log.show_all();
        assert_eq!(shown(&log), [1, 2, 3, 4]);
        assert!(log.shows(Severity::Info) && !log.checked_only);
    }

    #[test]
    fn the_list_stays_bounded() {
        let mut log = LogView::default();
        let many = (0..CAPACITY as u64 + 50)
            .map(|seq| line(seq, Severity::Info, None, "x"))
            .collect();
        log.add(many, &HashSet::new());
        assert_eq!(log.shown_len(), CAPACITY);
        assert_eq!(log.count(Severity::Info), CAPACITY);
        assert_eq!(log.shown(0).map(|line| line.seq), Some(50));
    }
}
