//! Everything the interface knows, and what its controls do. Only handlers and `poll` change it.

use crate::backend::{
    Audit, LaunchOrder, LaunchPlan, LockStatus, Notice, PlayerStatus, Snapshot, Target, UiCommand,
    UiEvent,
};
use crate::config::{Config, Profile, ProfileId, TileLayout};
use crate::diagnostics;
use crate::error::{ErrorInfo, Recovery};
use crate::instance::{InstanceId, InstanceState};
use crate::log_view::LogView;
use crate::rows::Rows;
use crate::toasts::Toasts;
use crate::util;
use crate::views::inspector::Inspection;
use crate::views::launch::LaunchForm;
use crate::views::profile_editor::ProfileForm;
use crate::views::queue::RulesForm;
use crate::worker::{Finished, Link, SendError};
use rune::{FileDialogError, FileDialogOptions, Tray, Tx, WindowHandle};
use std::collections::HashSet;
use std::mem::discriminant;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Instances,
    Profiles,
    Queue,
    Diagnostics,
    Settings,
}

impl Page {
    pub const ALL: [Page; 5] = [
        Page::Instances,
        Page::Profiles,
        Page::Queue,
        Page::Diagnostics,
        Page::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Instances => "Instances",
            Page::Profiles => "Profiles",
            Page::Queue => "Queue & rules",
            Page::Diagnostics => "Diagnostics & logs",
            Page::Settings => "Settings",
        }
    }
}

/// The dialog on top of the page.
pub enum Modal {
    Launch(Box<LaunchForm>),
    EditProfile(Box<ProfileForm>),
    DeleteProfile(ProfileId),
    Inspect(Box<Inspection>),
    Error(ErrorInfo),
    KillAll,
    ResetSettings,
    Quit,
    ReleaseLock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drawer {
    #[default]
    Closed,
    Open,
    /// As tall as the window allows, with the page dimmed behind it.
    Full,
}

pub struct Ui {
    link: Link,
    /// Tells when the worker has tidied up after `shut_down`.
    pub worker: Option<Finished>,
    /// Its icon stays for as long as this does.
    pub tray: Option<Tray>,
    /// Why there is no tray icon, so closing the window has to quit.
    pub tray_error: Option<String>,
    window: Option<WindowHandle>,
    pub config: Config,
    pub page: Page,
    /// `None` until the worker has reported in.
    pub elevated: Option<bool>,
    pub player: Option<PlayerStatus>,
    /// The first report about clients has arrived.
    pub ready: bool,
    pub rows: Rows,
    pub lock: LockStatus,
    /// Goes up when the lock changes hands, so its card can flash.
    pub lock_changes: u32,
    pub watching: bool,
    pub batch: Vec<InstanceId>,
    pub held: usize,
    pub audit: Option<Audit>,
    /// A refresh someone asked for hasn't finished yet.
    pub refreshing: bool,
    pub log: LogView,
    pub toasts: Toasts,
    pub modal: Option<Modal>,
    pub open_menu: Option<&'static str>,
    pub drawer: Drawer,
    /// No window is open, only the tray icon is there.
    pub closed: bool,
    pub checked_profiles: HashSet<ProfileId>,
    pub rules: RulesForm,
    quit: bool,
}

/// Swaps in a new value and says whether it was a different one.
fn changed<T: PartialEq>(slot: &mut T, new: T) -> bool {
    let different = *slot != new;
    *slot = new;
    different
}

impl Ui {
    pub fn new(link: Link, config: Config) -> Self {
        Self {
            link,
            worker: None,
            tray: None,
            tray_error: None,
            window: None,
            rules: RulesForm::from(&config.rules),
            config,
            page: Page::default(),
            elevated: None,
            player: None,
            ready: false,
            rows: Rows::default(),
            lock: LockStatus::Released,
            lock_changes: 0,
            watching: true,
            batch: Vec::new(),
            held: 0,
            audit: None,
            refreshing: false,
            log: LogView::default(),
            toasts: Toasts::default(),
            modal: None,
            open_menu: None,
            drawer: Drawer::default(),
            closed: false,
            checked_profiles: HashSet::new(),
            quit: false,
        }
    }

    /// Takes in what the worker sent. Returns whether the window needs drawing again.
    pub fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        let now = tx.clock();
        let mut redraw = false;
        while let Some(event) = self.link.next_event() {
            redraw |= self.apply(event, now);
        }
        // Nobody sees a message while the window is closed, so it waits.
        if !self.closed {
            redraw |= self.toasts.expire(now);
            if let Some(due) = self.toasts.next_due() {
                tx.wake_at(due);
            }
        }
        if self.quit {
            tx.quit();
        }
        if redraw {
            // Rune only animates what a click or a key caused, unless it is asked to.
            tx.animated();
        }
        redraw
    }

    pub fn apply(&mut self, event: UiEvent, now: f64) -> bool {
        match event {
            UiEvent::Elevated(elevated) => changed(&mut self.elevated, Some(elevated)),
            UiEvent::Player(player) => {
                let redraw = changed(&mut self.player, Some(player));
                // It says nothing about clients, whose own news may still be on its way.
                self.settle_toasts(|recovery| recovery == Recovery::ChoosePlayer, now);
                redraw
            }
            UiEvent::Snapshot(snapshot) => {
                let redraw = self.take_snapshot(*snapshot);
                self.settle_toasts(|_| true, now);
                redraw
            }
            UiEvent::Audit(audit) => {
                self.audit = Some(*audit);
                // It changes with every scan, and only one page shows it.
                std::mem::take(&mut self.refreshing) || self.page == Page::Diagnostics
            }
            UiEvent::Log(lines) => {
                self.log.add(lines, self.rows.checked());
                true
            }
            UiEvent::Notice(notice) => {
                self.toasts.push(notice, now);
                true
            }
            UiEvent::Autostart(on) => changed(&mut self.config.behavior.start_with_windows, on),
            UiEvent::QuitRequested => {
                self.quit = true;
                false
            }
            // Too late for whoever waited.
            UiEvent::Settled => false,
        }
    }

    fn take_snapshot(&mut self, new: Snapshot) -> bool {
        let checked = self.rows.checked().len();
        let mut redraw = !std::mem::replace(&mut self.ready, true);
        redraw |= self.rows.set(new.instances);
        if self.rows.checked().len() != checked {
            self.log.update(self.rows.checked());
        }
        if discriminant(&self.lock) != discriminant(&new.lock) {
            self.lock_changes += 1;
        }
        redraw |= changed(&mut self.lock, new.lock);
        redraw |= changed(&mut self.watching, new.watching);
        redraw |= changed(&mut self.batch, new.batch);
        redraw |= changed(&mut self.held, new.held);
        if let Some(Modal::Inspect(open)) = &self.modal
            && self.rows.get(open.id).is_none()
        {
            self.modal = None;
            redraw = true;
        }
        redraw
    }

    /// Returns whether the command is on its way. If not, a message says why.
    fn send(&mut self, command: UiCommand, tx: &mut Tx) -> bool {
        let Err(error) = self.link.send(command) else {
            return true;
        };
        let (cause, code) = match error {
            SendError::Busy => (
                "It is waiting for Windows to answer. Try again in a moment.",
                "WORKER_BUSY",
            ),
            SendError::Stopped => ("Quit MultiRoblox and start it again.", "WORKER_STOPPED"),
        };
        let error = ErrorInfo {
            summary: error.to_string(),
            cause: cause.into(),
            code: code.into(),
            recovery: None,
        };
        self.toasts.push(Notice::Error(error), tx.clock());
        false
    }

    // The window and the end of the program.

    /// Windows made a new window, which doesn't know the settings yet.
    pub fn attach(&mut self, window: WindowHandle, tx: &mut Tx) {
        window.set_always_on_top(self.config.interface.always_on_top);
        self.window = Some(window);
        self.closed = false;
        self.toasts.restart(tx.clock());
        if let Some(due) = self.toasts.next_due() {
            tx.wake_at(due);
        }
    }

    /// Closing the window only hides it.
    pub fn stays_in_tray(&self) -> bool {
        self.config.behavior.close_to_tray && !self.icon_missing()
    }

    /// Rune also returns a tray when Windows refused the icon, as a busy Explorer does at sign-in.
    pub fn icon_missing(&self) -> bool {
        let shown = self.tray.as_ref().and_then(Tray::host_shown);
        self.tray_error.is_some() || shown == Some(false)
    }

    /// Waits until the worker has saved what is unsaved. It works on afterwards.
    pub fn settle(&mut self, limit: Duration, tx: &mut Tx) {
        if self.link.send(UiCommand::Settle).is_err() {
            return;
        }
        let end = Instant::now() + limit;
        let left = || end.saturating_duration_since(Instant::now());
        while let Some(event) = self.link.wait_for_event(left()) {
            if event == UiEvent::Settled {
                return;
            }
            self.apply(event, tx.clock());
        }
    }

    /// Ends the worker and returns what to wait for.
    pub fn shut_down(&mut self) -> Option<Finished> {
        self.tray = None;
        // A worker that is gone or stuck can't be told. The caller only waits so long.
        let _ = self.link.send(UiCommand::Shutdown);
        self.worker.take()
    }

    // Clients.

    pub fn refresh(&mut self, tx: &mut Tx) {
        self.refreshing = self.send(UiCommand::Refresh, tx);
    }

    pub fn inspect(&mut self, id: InstanceId) {
        if let Some(row) = self.rows.get(id) {
            self.modal = Some(Modal::Inspect(Box::new(Inspection::new(&row.view))));
        }
    }

    pub fn open_launch(&mut self) {
        self.modal = Some(Modal::Launch(Box::new(LaunchForm::new(&self.config))));
    }

    pub fn launch(&mut self, order: LaunchOrder, tx: &mut Tx) {
        self.send(UiCommand::Launch(order), tx);
    }

    /// One client at the Roblox home page.
    pub fn launch_one(&mut self, tx: &mut Tx) {
        let order = LaunchOrder {
            plans: vec![LaunchPlan::default()],
            stagger: None,
            tile: false,
            hold: false,
        };
        self.launch(order, tx);
    }

    /// Starts saved profiles, or with `hold` leaves them in the queue until it is started.
    pub fn launch_profiles(&mut self, ids: &[ProfileId], hold: bool, tx: &mut Tx) {
        let profiles: Vec<&Profile> = ids
            .iter()
            .filter_map(|id| self.config.profile(*id))
            .collect();
        let mut orders = Vec::new();
        for profile in profiles {
            match order_for(profile, hold) {
                Ok(order) => orders.push(order),
                // The editor refuses arguments like these, so the settings file was edited by hand.
                Err(why) => {
                    let notice = Notice::Warning(format!("{}: {why}", profile.alias));
                    self.toasts.push(notice, tx.clock());
                }
            }
        }
        let windows: usize = orders.iter().map(|order| order.plans.len()).sum();
        for order in orders {
            self.launch(order, tx);
        }
        if hold && windows > 0 {
            let words = format!("Added {} to the queue", util::count(windows, "window"));
            self.toasts.push(Notice::Done(words), tx.clock());
        }
    }

    /// Why "Launch selected" can't do anything now.
    pub fn launch_checked_blocked(&self) -> Option<&'static str> {
        if self.page == Page::Profiles {
            self.checked_profiles
                .is_empty()
                .then_some("Select one or more profiles first")
        } else if self.rows.checked().is_empty() {
            Some("Select one or more clients that have closed first")
        } else {
            self.rows
                .checked_where(InstanceState::is_finished)
                .is_empty()
                .then_some("The selected clients are already running")
        }
    }

    /// Checked profiles on the profiles page, checked closed clients everywhere else.
    pub fn launch_checked(&mut self, tx: &mut Tx) {
        if self.page == Page::Profiles {
            let ids: Vec<ProfileId> = self
                .config
                .profiles
                .iter()
                .map(|profile| profile.id)
                .filter(|id| self.checked_profiles.contains(id))
                .collect();
            self.launch_profiles(&ids, false, tx);
            self.checked_profiles.clear();
        } else {
            let ids = self.rows.checked_where(InstanceState::is_finished);
            self.restart(ids, tx);
        }
    }

    /// Finished clients start again. Running ones are closed first.
    pub fn restart(&mut self, ids: Vec<InstanceId>, tx: &mut Tx) {
        self.send(UiCommand::Restart(ids), tx);
    }

    pub fn stop(&mut self, ids: Vec<InstanceId>, tx: &mut Tx) {
        self.send(UiCommand::Stop(ids), tx);
    }

    pub fn kill_all(&mut self, tx: &mut Tx) {
        self.send(UiCommand::KillAll, tx);
    }

    pub fn focus_client(&mut self, id: InstanceId, tx: &mut Tx) {
        self.send(UiCommand::Focus(id), tx);
    }

    /// Takes finished clients off the list.
    pub fn dismiss(&mut self, ids: Vec<InstanceId>, tx: &mut Tx) {
        self.send(UiCommand::Dismiss(ids), tx);
    }

    pub fn rename(&mut self, id: InstanceId, name: String, tx: &mut Tx) {
        self.send(UiCommand::Rename(id, name), tx);
    }

    pub fn start_queue(&mut self, tx: &mut Tx) {
        self.send(UiCommand::StartQueue, tx);
    }

    pub fn cancel_queue(&mut self, tx: &mut Tx) {
        self.send(UiCommand::CancelQueue, tx);
    }

    pub fn tile(&mut self, layout: TileLayout, tx: &mut Tx) {
        self.send(UiCommand::Tile(layout), tx);
    }

    // The table and the log share which clients are checked.

    pub fn toggle_row(&mut self, id: InstanceId) {
        self.rows.toggle(id);
        self.log.update(self.rows.checked());
    }

    pub fn toggle_shown_rows(&mut self) {
        self.rows.toggle_shown();
        self.log.update(self.rows.checked());
    }

    pub fn clear_checked_rows(&mut self) {
        self.rows.clear_checked();
        self.log.update(self.rows.checked());
    }

    /// Applies the log's filters again after one of them changed.
    pub fn update_log(&mut self) {
        self.log.update(self.rows.checked());
    }

    // The lock, the watcher and settings.

    /// How many clients Roblox closes once we let go of the lock. Clients that wait for it tell
    /// its new owner to close, until one is left.
    pub fn clients_at_risk(&self) -> usize {
        if !matches!(self.lock, LockStatus::Held { .. }) {
            return 0;
        }
        let mut open: usize = 0;
        for row in self.rows.all() {
            let state = &row.view.state;
            open += usize::from(state.can_stop() || *state == InstanceState::Stopping);
        }
        open.saturating_sub(1)
    }

    /// Asks first if that would close clients.
    pub fn release_lock(&mut self, tx: &mut Tx) {
        if self.clients_at_risk() > 0 {
            self.modal = Some(Modal::ReleaseLock);
        } else {
            self.set_lock(false, tx);
        }
    }

    pub fn set_lock(&mut self, on: bool, tx: &mut Tx) {
        self.send(UiCommand::SetLock(on), tx);
    }

    pub fn set_watching(&mut self, on: bool, tx: &mut Tx) {
        self.send(UiCommand::SetWatching(on), tx);
    }

    /// Changes the settings and passes them on. The worker saves them.
    pub fn change(&mut self, edit: impl FnOnce(&mut Config), tx: &mut Tx) {
        let on_top = self.config.interface.always_on_top;
        edit(&mut self.config);
        if let Some(window) = &self.window
            && self.config.interface.always_on_top != on_top
        {
            window.set_always_on_top(!on_top);
        }
        self.send(UiCommand::Configure(Box::new(self.config.clone())), tx);
    }

    pub fn reset_settings(&mut self, tx: &mut Tx) {
        self.change(Config::reset_options, tx);
        self.rules = RulesForm::from(&self.config.rules);
    }

    pub fn delete_profile(&mut self, id: ProfileId, tx: &mut Tx) {
        self.checked_profiles.remove(&id);
        self.change(
            |config| config.profiles.retain(|profile| profile.id != id),
            tx,
        );
    }

    pub fn open_config_folder(&mut self, tx: &mut Tx) {
        self.send(UiCommand::OpenConfigFolder, tx);
    }

    pub fn choose_player(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose the Roblox player".into(),
            ..FileDialogOptions::new().filter("Programs", &["exe"])
        };
        tx.open_file(options, |s: &mut Ui, picked, tx| match picked {
            Ok(Some(path)) => s.change(|config| config.client.exe = Some(path), tx),
            Ok(None) => {}
            Err(error) => s.dialog_failed(&error, Recovery::ChoosePlayer, tx),
        });
    }

    pub fn export(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Export diagnostics".into(),
            file_name: Some(diagnostics::file_name()),
            ..FileDialogOptions::new().filter("JSON report", &["json"])
        };
        tx.save_file(options, |s: &mut Ui, picked, tx| match picked {
            Ok(Some(path)) => _ = s.send(UiCommand::Export(path), tx),
            Ok(None) => {}
            Err(error) => s.dialog_failed(&error, Recovery::ExportAgain, tx),
        });
    }

    fn dialog_failed(&mut self, error: &FileDialogError, recovery: Recovery, tx: &mut Tx) {
        let error = ErrorInfo {
            summary: "The file window didn't open".into(),
            cause: "Windows couldn't show it. Trying again usually works.".into(),
            code: error.0.clone(),
            recovery: Some(recovery),
        };
        self.toasts.push(Notice::Error(error), tx.clock());
    }

    // Errors.

    /// Whether the trouble behind an error has ended by itself. Its button must not work anymore
    /// then: launching a client again that runs by now would close it.
    pub fn is_settled(&self, recovery: Recovery) -> bool {
        let client = |id, still: fn(&InstanceState) -> bool| {
            self.rows.get(id).is_some_and(|row| still(&row.view.state))
        };
        match recovery {
            Recovery::Relaunch(id) => !client(id, InstanceState::is_finished),
            Recovery::Stop(id) => !client(id, InstanceState::can_stop),
            Recovery::TakeLock => matches!(self.lock, LockStatus::Held { .. }),
            Recovery::ChoosePlayer => self
                .player
                .as_ref()
                .is_some_and(|player| !player.is_missing()),
            Recovery::SaveSettings
            | Recovery::Refresh
            | Recovery::OpenLogs
            | Recovery::OpenProfiles
            | Recovery::ExportAgain => false,
        }
    }

    fn settle_toasts(&mut self, known: impl Fn(Recovery) -> bool, now: f64) {
        let mut toasts = std::mem::take(&mut self.toasts);
        toasts.settle(|recovery| known(recovery) && self.is_settled(recovery), now);
        self.toasts = toasts;
    }

    pub fn recover(&mut self, recovery: Recovery, tx: &mut Tx) {
        self.toasts.resolve(recovery);
        if self.is_settled(recovery) {
            return;
        }
        match recovery {
            Recovery::Relaunch(id) => self.restart(vec![id], tx),
            Recovery::Stop(id) => self.stop(vec![id], tx),
            Recovery::TakeLock => self.set_lock(true, tx),
            Recovery::SaveSettings => self.change(|_| {}, tx),
            Recovery::Refresh => self.refresh(tx),
            Recovery::OpenLogs => self.page = Page::Diagnostics,
            Recovery::ChoosePlayer => self.choose_player(tx),
            Recovery::OpenProfiles => self.page = Page::Profiles,
            Recovery::ExportAgain => self.export(tx),
        }
    }

    // Navigation.

    pub fn show(&mut self, page: Page) {
        self.page = page;
        self.open_menu = None;
    }

    pub fn toggle_drawer(&mut self) {
        self.drawer = match self.drawer {
            Drawer::Closed => Drawer::Open,
            Drawer::Open | Drawer::Full => Drawer::Closed,
        };
    }

    /// Closes whatever is on top. Returns whether there was anything.
    pub fn escape(&mut self) -> bool {
        if self.open_menu.take().is_some() || self.modal.take().is_some() {
            return true;
        }
        if self.drawer == Drawer::Full {
            self.drawer = Drawer::Open;
        } else if self.page == Page::Instances && !self.rows.checked().is_empty() {
            self.clear_checked_rows();
        } else if self.page == Page::Profiles && !self.checked_profiles.is_empty() {
            self.checked_profiles.clear();
        } else if self.drawer == Drawer::Open {
            self.drawer = Drawer::Closed;
        } else {
            return false;
        }
        true
    }
}

/// What the button for a recovery says.
pub fn recovery_label(recovery: Recovery) -> &'static str {
    match recovery {
        Recovery::Relaunch(_) => "Launch again",
        Recovery::Stop(_) => "Terminate again",
        Recovery::TakeLock => "Take the lock",
        Recovery::SaveSettings => "Save again",
        Recovery::Refresh => "Refresh",
        Recovery::OpenLogs => "Open logs",
        Recovery::ChoosePlayer => "Choose player",
        Recovery::OpenProfiles => "Open profiles",
        Recovery::ExportAgain => "Export again",
    }
}

/// The launch a profile stands for.
pub fn order_for(profile: &Profile, hold: bool) -> Result<LaunchOrder, String> {
    let args = util::split_args(&profile.args)?;
    let target = profile.link.clone().map_or(Target::Home, Target::Link);
    let windows = profile.windows.max(1);
    let plans = (1..=windows)
        .map(|n| LaunchPlan {
            label: Some(if windows == 1 {
                profile.alias.clone()
            } else {
                format!("{} {n}", profile.alias)
            }),
            target: target.clone(),
            exe: profile.exe.clone(),
            args: args.clone(),
        })
        .collect();
    Ok(LaunchOrder {
        plans,
        stagger: profile.stagger_ms.map(Duration::from_millis),
        tile: profile.tile,
        hold,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::InstanceView;
    use crate::error::BackendError;
    use crate::worker::{WorkerEnd, channel};
    use chrono::Local;

    fn ui() -> (Ui, WorkerEnd) {
        let (link, end) = channel();
        (Ui::new(link, Config::default()), end)
    }

    fn sent(end: &WorkerEnd) -> Vec<UiCommand> {
        end.commands.try_iter().collect()
    }

    fn client(id: InstanceId, state: InstanceState) -> InstanceView {
        InstanceView {
            id,
            label: format!("Roblox #{id}"),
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

    fn snapshot(instances: Vec<InstanceView>) -> UiEvent {
        UiEvent::Snapshot(Box::new(Snapshot {
            instances,
            lock: LockStatus::Released,
            watching: true,
            batch: Vec::new(),
            held: 0,
        }))
    }

    #[test]
    fn only_visible_changes_redraw() {
        let (mut s, _end) = ui();
        assert!(s.apply(snapshot(Vec::new()), 0.0), "the loading state ends");
        assert!(!s.apply(snapshot(Vec::new()), 0.0));
        assert!(s.apply(snapshot(vec![client(1, InstanceState::Running)]), 0.0));
        let audit = || {
            UiEvent::Audit(Box::new(Audit {
                scanned_at: Local::now(),
                scan_took: Duration::ZERO,
                launched: Vec::new(),
                adopted: Vec::new(),
                last_error: None,
            }))
        };
        assert!(!s.apply(audit(), 0.0));
        s.refreshing = true;
        assert!(s.apply(audit(), 0.0), "the refresh spinner stops");
        s.page = Page::Diagnostics;
        assert!(s.apply(audit(), 0.0));
    }

    #[test]
    fn the_lock_card_flashes_only_when_the_lock_changes_hands() {
        let (mut s, _end) = ui();
        let held = |since| {
            UiEvent::Snapshot(Box::new(Snapshot {
                instances: Vec::new(),
                lock: LockStatus::Held { since },
                watching: true,
                batch: Vec::new(),
                held: 0,
            }))
        };
        s.apply(held(Local::now()), 0.0);
        s.apply(held(Local::now()), 0.0);
        assert_eq!(s.lock_changes, 1);
        s.apply(snapshot(Vec::new()), 0.0);
        assert_eq!(s.lock_changes, 2);
    }

    #[test]
    fn a_dead_worker_is_reported_instead_of_ignored() {
        let (mut s, end) = ui();
        drop(end);
        s.refresh(&mut Tx::at(1.0));
        let [toast] = s.toasts.list() else {
            panic!("one toast")
        };
        assert!(matches!(&toast.notice, Notice::Error(error) if error.code == "WORKER_STOPPED"));
        assert!(!s.refreshing, "no answer will come");
    }

    #[test]
    fn launch_selected_follows_the_page_and_says_why_it_cannot() {
        let (mut s, end) = ui();
        let tx = &mut Tx::at(0.0);
        s.apply(
            snapshot(vec![
                client(1, InstanceState::Running),
                client(2, InstanceState::Idle),
            ]),
            0.0,
        );
        assert!(s.launch_checked_blocked().is_some());
        s.toggle_row(1);
        assert_eq!(
            s.launch_checked_blocked(),
            Some("The selected clients are already running")
        );
        s.toggle_row(2);
        assert_eq!(s.launch_checked_blocked(), None);
        s.launch_checked(tx);
        assert_eq!(sent(&end), [UiCommand::Restart(vec![2])]);

        s.page = Page::Profiles;
        assert!(s.launch_checked_blocked().is_some());
        let id = s.config.put_profile(Profile {
            alias: "Farm".into(),
            windows: 2,
            stagger_ms: Some(1500),
            args: r#"--fps "60 max""#.into(),
            ..Profile::default()
        });
        s.checked_profiles.insert(id);
        s.launch_checked(tx);
        let [UiCommand::Launch(order)] = &sent(&end)[..] else {
            panic!("one launch")
        };
        let labels: Vec<_> = order
            .plans
            .iter()
            .filter_map(|p| p.label.as_deref())
            .collect();
        assert_eq!(labels, ["Farm 1", "Farm 2"]);
        assert_eq!(order.plans[0].args, ["--fps", "60 max"]);
        assert_eq!(order.stagger, Some(Duration::from_millis(1500)));
        assert!(!order.hold);
    }

    #[test]
    fn a_broken_profile_does_not_stop_the_others() {
        let (mut s, end) = ui();
        let broken = s.config.put_profile(Profile {
            alias: "Broken".into(),
            args: "\"open".into(),
            ..Profile::default()
        });
        let fine = s.config.put_profile(Profile {
            alias: "Fine".into(),
            ..Profile::default()
        });
        s.launch_profiles(&[broken, fine], true, &mut Tx::at(0.0));
        assert!(matches!(&sent(&end)[..], [UiCommand::Launch(order)] if order.hold));
        let notices: Vec<_> = s.toasts.list().iter().map(|t| &t.notice).collect();
        assert!(matches!(notices[..], [Notice::Warning(_), Notice::Done(_)]));
    }

    #[test]
    fn resetting_keeps_profiles_and_reaches_the_worker() {
        let (mut s, end) = ui();
        s.config.put_profile(Profile::default());
        s.config.rules.stagger_ms = 9000;
        s.reset_settings(&mut Tx::at(0.0));
        let [UiCommand::Configure(config)] = &sent(&end)[..] else {
            panic!("one command")
        };
        assert_eq!(config.profiles.len(), 1);
        assert_eq!(config.rules, crate::config::Rules::default());
    }

    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let (mut s, _end) = ui();
        s.apply(snapshot(vec![client(1, InstanceState::Running)]), 0.0);
        s.toggle_row(1);
        s.drawer = Drawer::Full;
        s.modal = Some(Modal::KillAll);
        s.open_menu = Some("sort");
        assert!(s.escape() && s.open_menu.is_none() && s.modal.is_some());
        assert!(s.escape() && s.modal.is_none());
        assert!(s.escape() && s.drawer == Drawer::Open);
        assert!(s.escape() && s.rows.checked().is_empty());
        assert!(s.escape() && s.drawer == Drawer::Closed);
        assert!(!s.escape());
    }

    #[test]
    fn the_inspector_closes_with_its_client() {
        let (mut s, _end) = ui();
        s.apply(snapshot(vec![client(1, InstanceState::Running)]), 0.0);
        s.inspect(1);
        s.apply(snapshot(vec![client(1, InstanceState::Stopping)]), 0.0);
        assert!(s.modal.is_some());
        s.apply(snapshot(Vec::new()), 0.0);
        assert!(s.modal.is_none());
    }

    #[test]
    fn an_error_leaves_once_its_trouble_is_over() {
        let (mut s, end) = ui();
        s.apply(snapshot(vec![client(1, InstanceState::Idle)]), 0.0);
        let failed = BackendError::ClosedEarly { code: None }.info(Some(Recovery::Relaunch(1)));
        s.apply(UiEvent::Notice(Notice::Error(failed)), 0.0);
        assert!(!s.toasts.expire(100.0), "it still needs someone");
        s.apply(snapshot(vec![client(1, InstanceState::Queued)]), 100.0);
        assert!(s.toasts.expire(100.0) && s.toasts.list().is_empty());
        s.recover(Recovery::Relaunch(1), &mut Tx::at(100.0));
        assert!(
            sent(&end).is_empty(),
            "a late press must not close it again"
        );
    }

    #[test]
    fn news_about_the_player_leaves_errors_about_clients_alone() {
        let (mut s, _end) = ui();
        s.apply(snapshot(vec![client(1, InstanceState::Stopping)]), 0.0);
        let refused = BackendError::StillRunning.info(Some(Recovery::Stop(1)));
        s.apply(UiEvent::Notice(Notice::Error(refused)), 0.0);
        // The client runs on, but that snapshot is still on its way.
        s.apply(UiEvent::Player(PlayerStatus::Missing), 0.0);
        s.apply(snapshot(vec![client(1, InstanceState::Running)]), 0.0);
        assert!(!s.toasts.expire(100.0));

        let missing = BackendError::ClientMissing.info(Some(Recovery::ChoosePlayer));
        s.apply(UiEvent::Notice(Notice::Error(missing)), 100.0);
        assert!(!s.toasts.expire(200.0));
        s.apply(UiEvent::Player(PlayerStatus::HandlerOnly), 200.0);
        assert!(s.toasts.expire(200.0));
        assert_eq!(s.toasts.list().len(), 1);
    }

    #[test]
    fn every_recovery_does_something() {
        let (mut s, end) = ui();
        s.apply(
            snapshot(vec![
                client(2, InstanceState::Idle),
                client(3, InstanceState::Running),
            ]),
            0.0,
        );
        let tx = &mut Tx::at(0.0);
        for (recovery, command) in [
            (Recovery::Relaunch(2), UiCommand::Restart(vec![2])),
            (Recovery::Stop(3), UiCommand::Stop(vec![3])),
            (Recovery::TakeLock, UiCommand::SetLock(true)),
            (Recovery::Refresh, UiCommand::Refresh),
        ] {
            s.recover(recovery, tx);
            assert_eq!(sent(&end), [command]);
            assert!(!recovery_label(recovery).is_empty());
        }
        s.recover(Recovery::SaveSettings, tx);
        assert!(matches!(sent(&end)[..], [UiCommand::Configure(_)]));
        s.recover(Recovery::OpenLogs, tx);
        assert_eq!(s.page, Page::Diagnostics);
        s.recover(Recovery::OpenProfiles, tx);
        assert_eq!(s.page, Page::Profiles);
        let error = BackendError::ProcessGone.info(Some(Recovery::Refresh));
        s.apply(UiEvent::Notice(Notice::Error(error)), 0.0);
        assert_eq!(s.toasts.list().len(), 1);
    }
}
