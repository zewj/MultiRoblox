//! The client table's model: search, filter, sorting and which rows are checked.

use crate::backend::{InstanceView, Retry};
use crate::instance::{InstanceId, InstanceState};
use crate::util::{fmt_bytes, fmt_duration};
use rune::TextEdit;
use std::cmp::Ordering;
use std::collections::HashSet;

/// Shown where a value isn't known.
pub const UNKNOWN: &str = "–";

/// Why a client isn't running any more.
#[derive(Clone, Debug, PartialEq)]
pub struct Ending {
    pub words: String,
    /// What the words leave out.
    pub detail: Option<String>,
}

impl Ending {
    fn of(view: &InstanceView) -> Option<Self> {
        let (words, detail) = match &view.state {
            InstanceState::Exited(exit) => (exit.describe(), None),
            InstanceState::Failed(error) => {
                let detail = format!("{}. {}", error.summary, error.cause);
                (error.summary.clone(), Some(detail))
            }
            InstanceState::Idle
            | InstanceState::Queued
            | InstanceState::PreparingLock
            | InstanceState::Spawning
            | InstanceState::Running
            | InstanceState::Stopping => return None,
        };
        let Some(Retry { attempt, of }) = view.retry else {
            return Some(Self { words, detail });
        };
        let why = detail.unwrap_or_else(|| format!("{words}."));
        Some(Self {
            words: format!("Trying again soon ({attempt} of {of})"),
            detail: Some(format!(
                "{why} MultiRoblox starts it again by itself, attempt {attempt} of {of}."
            )),
        })
    }
}

/// A client with its values written out, so drawing it formats nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub view: InstanceView,
    pub pid: String,
    pub place: String,
    pub uptime: String,
    pub memory: String,
    pub cpu: String,
    pub ending: Option<Ending>,
    /// What search looks through, in lower case.
    haystack: String,
}

impl Row {
    fn new(view: InstanceView) -> Self {
        let or_unknown = |text: Option<String>| text.unwrap_or_else(|| UNKNOWN.to_owned());
        let pid = or_unknown(view.pid.map(|pid| pid.to_string()));
        let place = view.place.clone().unwrap_or_else(|| "Unknown place".into());
        let haystack = format!("{}\n{pid}\n{place}\n{}", view.label, view.state.label());
        Self {
            place,
            uptime: or_unknown(view.uptime.map(fmt_duration)),
            memory: or_unknown(view.memory.map(fmt_bytes)),
            cpu: or_unknown(view.cpu.map(|cpu| format!("{cpu:.1}%"))),
            ending: Ending::of(&view),
            haystack: haystack.to_lowercase(),
            pid,
            view,
        }
    }

    pub fn id(&self) -> InstanceId {
        self.view.id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Running,
    Launching,
    Exited,
    Error,
}

impl Filter {
    pub const ALL: [Filter; 5] = [
        Filter::All,
        Filter::Running,
        Filter::Launching,
        Filter::Exited,
        Filter::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Running => "Running",
            Filter::Launching => "Launching",
            Filter::Exited => "Exited",
            Filter::Error => "Error",
        }
    }

    fn accepts(self, state: &InstanceState) -> bool {
        match self {
            Filter::All => true,
            Filter::Running => matches!(state, InstanceState::Running | InstanceState::Stopping),
            Filter::Launching => state.is_launching(),
            Filter::Exited => matches!(state, InstanceState::Idle | InstanceState::Exited(_)),
            Filter::Error => matches!(state, InstanceState::Failed(_)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    /// The order the clients were launched or found in.
    #[default]
    Added,
    Name,
    Pid,
    State,
    Place,
    Uptime,
    Memory,
}

impl SortKey {
    pub const ALL: [SortKey; 7] = [
        SortKey::Added,
        SortKey::Name,
        SortKey::Pid,
        SortKey::State,
        SortKey::Place,
        SortKey::Uptime,
        SortKey::Memory,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Added => "Added",
            SortKey::Name => "Name",
            SortKey::Pid => "PID",
            SortKey::State => "State",
            SortKey::Place => "Place",
            SortKey::Uptime => "Uptime",
            SortKey::Memory => "Memory",
        }
    }

    /// Someone who sorts by memory is looking for the biggest one.
    pub fn starts_descending(self) -> bool {
        matches!(self, SortKey::Uptime | SortKey::Memory)
    }

    fn compare(self, a: &InstanceView, b: &InstanceView, descending: bool) -> Ordering {
        let directed = |order: Ordering| if descending { order.reverse() } else { order };
        // Unknown values stay at the bottom whichever way the column is sorted.
        fn known<T: Ord>(
            a: Option<T>,
            b: Option<T>,
            directed: impl Fn(Ordering) -> Ordering,
        ) -> Ordering {
            match (a, b) {
                (Some(a), Some(b)) => directed(a.cmp(&b)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        }
        match self {
            SortKey::Added => directed(a.id.cmp(&b.id)),
            SortKey::Name => directed(a.label.to_lowercase().cmp(&b.label.to_lowercase())),
            SortKey::Pid => known(a.pid, b.pid, directed),
            SortKey::State => directed(rank(&a.state).cmp(&rank(&b.state))),
            SortKey::Place => known(a.place.as_deref(), b.place.as_deref(), directed),
            SortKey::Uptime => known(a.uptime, b.uptime, directed),
            SortKey::Memory => known(a.memory, b.memory, directed),
        }
    }
}

/// Busiest first.
fn rank(state: &InstanceState) -> u8 {
    match state {
        InstanceState::Running => 0,
        InstanceState::Stopping => 1,
        InstanceState::Spawning => 2,
        InstanceState::PreparingLock => 3,
        InstanceState::Queued => 4,
        InstanceState::Failed(_) => 5,
        InstanceState::Exited(_) => 6,
        InstanceState::Idle => 7,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sort {
    pub by: SortKey,
    pub descending: bool,
}

/// Figures for the summary cards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub running: usize,
    pub launching: usize,
    /// `None` while no client reports its memory.
    pub memory: Option<String>,
    pub cpu: Option<String>,
}

#[derive(Default)]
pub struct Rows {
    all: Vec<Row>,
    /// Indices into `all` that pass the search and filter, in display order.
    shown: Vec<usize>,
    checked: HashSet<InstanceId>,
    pub search: TextEdit,
    filter: Filter,
    sort: Sort,
    totals: Totals,
}

impl Rows {
    /// Takes over what the worker reported. Returns whether anything looks different.
    pub fn set(&mut self, instances: Vec<InstanceView>) -> bool {
        if self.all.len() == instances.len()
            && self
                .all
                .iter()
                .zip(&instances)
                .all(|(row, new)| row.view == *new)
        {
            return false;
        }
        self.all = instances.into_iter().map(Row::new).collect();
        self.checked
            .retain(|id| self.all.iter().any(|row| row.id() == *id));
        let sum = |values: Vec<f64>| (!values.is_empty()).then(|| values.iter().sum::<f64>());
        let memory = sum(self
            .all
            .iter()
            .filter_map(|r| r.view.memory.map(|m| m as f64))
            .collect());
        let cpu = sum(self
            .all
            .iter()
            .filter_map(|r| r.view.cpu.map(f64::from))
            .collect());
        self.totals = Totals {
            running: self.count(Filter::Running),
            launching: self.count(Filter::Launching),
            memory: memory.map(|bytes| fmt_bytes(bytes as u64)),
            cpu: cpu.map(|percent| format!("{percent:.1}%")),
        };
        self.update();
        true
    }

    /// Applies the search, filter and sorting again. Call it after `search` was edited.
    pub fn update(&mut self) {
        let search = self.search.text.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        self.shown = (0..self.all.len())
            .filter(|&i| {
                let row = &self.all[i];
                self.filter.accepts(&row.view.state)
                    && words.iter().all(|word| row.haystack.contains(word))
            })
            .collect();
        let Sort { by, descending } = self.sort;
        let all = &self.all;
        self.shown.sort_by(|&a, &b| {
            let (a, b) = (&all[a].view, &all[b].view);
            by.compare(a, b, descending).then(a.id.cmp(&b.id))
        });
    }

    pub fn all(&self) -> &[Row] {
        &self.all
    }

    pub fn shown(&self) -> impl ExactSizeIterator<Item = &Row> {
        self.shown.iter().map(|&i| &self.all[i])
    }

    pub fn get(&self, id: InstanceId) -> Option<&Row> {
        self.all.iter().find(|row| row.id() == id)
    }

    pub fn totals(&self) -> &Totals {
        &self.totals
    }

    pub fn count(&self, filter: Filter) -> usize {
        self.all
            .iter()
            .filter(|row| filter.accepts(&row.view.state))
            .count()
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
        self.update();
    }

    /// Back to every row.
    pub fn clear_filters(&mut self) {
        self.search.clear();
        self.set_filter(Filter::All);
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// Sorting by the same column again turns it around.
    pub fn sort_by(&mut self, by: SortKey) {
        self.sort = Sort {
            by,
            descending: if self.sort.by == by {
                !self.sort.descending
            } else {
                by.starts_descending()
            },
        };
        self.update();
    }

    pub fn checked(&self) -> &HashSet<InstanceId> {
        &self.checked
    }

    pub fn is_checked(&self, id: InstanceId) -> bool {
        self.checked.contains(&id)
    }

    pub fn toggle(&mut self, id: InstanceId) {
        if !self.checked.remove(&id) {
            self.checked.insert(id);
        }
    }

    /// `None` when only some of the shown rows are checked.
    pub fn all_shown_checked(&self) -> Option<bool> {
        let checked = self.shown().filter(|row| self.is_checked(row.id())).count();
        match checked {
            0 => Some(false),
            n if n == self.shown.len() => Some(true),
            _ => None,
        }
    }

    /// Checks every shown row, or clears them if they all were. Hidden rows keep their state.
    pub fn toggle_shown(&mut self) {
        let ids: Vec<InstanceId> = self.shown().map(Row::id).collect();
        if self.all_shown_checked() == Some(true) {
            for id in ids {
                self.checked.remove(&id);
            }
        } else {
            self.checked.extend(ids);
        }
    }

    pub fn clear_checked(&mut self) {
        self.checked.clear();
    }

    /// The checked clients an action makes sense for, in the order they were added.
    pub fn checked_where(&self, fits: impl Fn(&InstanceState) -> bool) -> Vec<InstanceId> {
        self.all
            .iter()
            .filter(|row| self.is_checked(row.id()) && fits(&row.view.state))
            .map(Row::id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::BackendError;
    use crate::instance::{ExitCause, ExitInfo};
    use std::time::Duration;

    fn client(id: InstanceId, label: &str, state: InstanceState) -> InstanceView {
        InstanceView {
            id,
            label: label.into(),
            state,
            adopted: false,
            place: None,
            pid: None,
            path: String::new(),
            has_window: false,
            uptime: None,
            memory: None,
            cpu: None,
            retry: None,
        }
    }

    fn failed() -> InstanceState {
        InstanceState::Failed(BackendError::NoWindow { seconds: 60 }.info(None))
    }

    fn exited() -> InstanceState {
        InstanceState::Exited(ExitInfo {
            code: Some(0),
            cause: ExitCause::Closed,
        })
    }

    /// Five clients, one for each kind of state.
    fn table() -> Rows {
        let mut rows = Rows::default();
        rows.set(vec![
            InstanceView {
                pid: Some(4100),
                place: Some("Place 920587237".into()),
                uptime: Some(Duration::from_secs(300)),
                memory: Some(900 << 20),
                cpu: Some(4.0),
                ..client(1, "Main", InstanceState::Running)
            },
            InstanceView {
                pid: Some(97),
                uptime: Some(Duration::from_secs(4000)),
                memory: Some(1200 << 20),
                cpu: Some(6.5),
                ..client(2, "alt farm", InstanceState::Running)
            },
            client(3, "Trade alt", InstanceState::Spawning),
            client(4, "Old one", exited()),
            client(5, "Broken", failed()),
        ]);
        rows
    }

    fn shown(rows: &Rows) -> Vec<InstanceId> {
        rows.shown().map(Row::id).collect()
    }

    fn search(rows: &mut Rows, words: &str) -> Vec<InstanceId> {
        rows.search = TextEdit::new(words);
        rows.update();
        shown(rows)
    }

    #[test]
    fn search_looks_at_name_pid_state_and_place() {
        let mut rows = table();
        assert_eq!(search(&mut rows, "ALT"), [2, 3]);
        assert_eq!(search(&mut rows, "4100"), [1]);
        assert_eq!(search(&mut rows, "failed"), [5]);
        assert_eq!(search(&mut rows, "920587237"), [1]);
        assert_eq!(search(&mut rows, "alt running"), [2], "every word counts");
        assert!(search(&mut rows, "nothing").is_empty());
        assert_eq!(search(&mut rows, "  "), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn filters_and_their_counts_agree() {
        let mut rows = table();
        let expected: [&[InstanceId]; 5] = [&[1, 2, 3, 4, 5], &[1, 2], &[3], &[4], &[5]];
        for (filter, ids) in Filter::ALL.into_iter().zip(expected) {
            rows.set_filter(filter);
            assert_eq!(shown(&rows), ids, "{filter:?}");
            assert_eq!(rows.count(filter), ids.len());
        }
        rows.search = TextEdit::new("alt");
        rows.set_filter(Filter::Running);
        assert_eq!(shown(&rows), [2], "search and filter work together");
        rows.clear_filters();
        assert_eq!(shown(&rows).len(), 5);
    }

    #[test]
    fn sorting_flips_and_keeps_unknown_values_last() {
        let mut rows = table();
        rows.sort_by(SortKey::Memory);
        assert_eq!(shown(&rows), [2, 1, 3, 4, 5], "biggest first");
        rows.sort_by(SortKey::Memory);
        assert_eq!(shown(&rows), [1, 2, 3, 4, 5], "unknown still last");
        rows.sort_by(SortKey::Pid);
        assert_eq!(shown(&rows), [2, 1, 3, 4, 5], "by number, not by text");
        rows.sort_by(SortKey::Name);
        assert_eq!(shown(&rows), [2, 5, 1, 4, 3], "capitals don't matter");
        rows.sort_by(SortKey::State);
        assert_eq!(shown(&rows), [1, 2, 3, 5, 4]);
        rows.sort_by(SortKey::Place);
        rows.sort_by(SortKey::Place);
        assert_eq!(shown(&rows), [1, 2, 3, 4, 5], "no place is last both ways");
        rows.sort_by(SortKey::Added);
        rows.sort_by(SortKey::Added);
        assert_eq!(shown(&rows), [5, 4, 3, 2, 1]);
    }

    #[test]
    fn checking_all_only_touches_shown_rows() {
        let mut rows = table();
        rows.toggle(5);
        rows.set_filter(Filter::Running);
        assert_eq!(rows.all_shown_checked(), Some(false));
        rows.toggle(1);
        assert_eq!(rows.all_shown_checked(), None);
        rows.toggle_shown();
        assert_eq!(rows.all_shown_checked(), Some(true));
        assert!(rows.is_checked(5), "hidden rows stay checked");
        rows.toggle_shown();
        assert_eq!(rows.checked().len(), 1);
    }

    #[test]
    fn checked_rows_are_forgotten_with_their_client() {
        let mut rows = table();
        rows.toggle(1);
        rows.toggle(4);
        assert_eq!(rows.checked_where(InstanceState::is_finished), [4]);
        assert_eq!(rows.checked_where(InstanceState::can_stop), [1]);
        rows.set(vec![client(4, "Old one", exited())]);
        assert_eq!(rows.checked().len(), 1);
    }

    #[test]
    fn totals_only_add_up_known_values() {
        let mut rows = table();
        assert_eq!(rows.totals().running, 2);
        assert_eq!(rows.totals().launching, 1);
        assert_eq!(rows.totals().memory.as_deref(), Some("2.05 GB"));
        assert_eq!(rows.totals().cpu.as_deref(), Some("10.5%"));
        rows.set(vec![client(4, "Old one", exited())]);
        assert_eq!(rows.totals().memory, None);
    }

    #[test]
    fn endings_say_why_and_what_happens_next() {
        let mut rows = table();
        let ending = |rows: &Rows, id| rows.get(id).unwrap().ending.clone();
        assert_eq!(ending(&rows, 1), None);
        assert_eq!(ending(&rows, 3), None);
        assert_eq!(ending(&rows, 4).unwrap().words, "Closed, exit code 0");
        let broken = ending(&rows, 5).unwrap();
        assert_eq!(broken.words, "No Roblox window opened within 60 seconds");
        assert!(broken.detail.unwrap().starts_with(&broken.words));

        rows.set(vec![InstanceView {
            retry: Some(Retry { attempt: 2, of: 3 }),
            ..client(4, "Old one", exited())
        }]);
        let coming = ending(&rows, 4).unwrap();
        assert_eq!(coming.words, "Trying again soon (2 of 3)");
        let detail = coming.detail.unwrap();
        assert!(detail.starts_with("Closed, exit code 0. "), "{detail}");
    }

    #[test]
    fn the_same_report_twice_changes_nothing() {
        let mut rows = table();
        let same: Vec<_> = rows.all().iter().map(|row| row.view.clone()).collect();
        assert!(!rows.set(same));
    }
}
