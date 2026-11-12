//! The egui application: top bar, section rail, and the Windows, Games, Presets,
//! Settings and Log pages.

use crate::monitor::{Instance, Level, LockState, Monitor, Snapshot};
use crate::platform;
use crate::settings::{Game, Preset, Settings};
use crate::theme;
use crate::tray::{self, Tray, TrayCommand, TrayQueue};
use crate::util::{describe_link, fmt_bytes, fmt_duration, parse_launch_target};
use crate::widgets::{self, ButtonKind};
use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Order, RichText,
    ScrollArea, Sense, Stroke, TextEdit, UiBuilder, ViewportCommand, WindowLevel,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Windows,
    Games,
    Presets,
    Settings,
    Log,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Windows,
        Tab::Games,
        Tab::Presets,
        Tab::Settings,
        Tab::Log,
    ];

    pub fn from_arg(s: &str) -> Option<Tab> {
        match s.to_ascii_lowercase().as_str() {
            "windows" | "instances" | "dashboard" | "home" => Some(Tab::Windows),
            "games" => Some(Tab::Games),
            "presets" => Some(Tab::Presets),
            "settings" => Some(Tab::Settings),
            "log" => Some(Tab::Log),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Windows => "Windows",
            Tab::Games => "Games",
            Tab::Presets => "Presets",
            Tab::Settings => "Settings",
            Tab::Log => "Log",
        }
    }
}

pub struct StartOptions {
    pub start_hidden: bool,
    pub tab: Tab,
}

struct Toast {
    until: Instant,
    text: String,
    color: Color32,
}

pub struct App {
    settings: Settings,
    settings_dirty: bool,
    monitor: Monitor,
    tray: Option<Tray>,
    tray_queue: TrayQueue,
    tab: Tab,
    join_input: String,
    launch_count: u32,
    new_game_name: String,
    new_game_link: String,
    /// Notes typed next to a window. Kept per process, so they vanish with it.
    labels: HashMap<u32, String>,
    really_quit: bool,
    hidden: bool,
    hide_hint_shown: bool,
    logo: Option<egui::TextureHandle>,
    roblox_exe: Option<PathBuf>,
    toast: Option<Toast>,
    /// A destructive button armed by a first click: its key and when the arming expires.
    armed: Option<(String, Instant)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings, opts: StartOptions) -> Self {
        theme::apply(&cc.egui_ctx);

        let logo = image::load_from_memory(include_bytes!("../assets/icon.png"))
            .ok()
            .map(|img| {
                let img = img.to_rgba8();
                let (w, h) = img.dimensions();
                let ci = egui::ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    img.as_raw(),
                );
                cc.egui_ctx
                    .load_texture("logo", ci, egui::TextureOptions::LINEAR)
            });

        let monitor = Monitor::start(cc.egui_ctx.clone());
        {
            let mut s = monitor.shared.lock().unwrap();
            s.tag_titles = settings.tag_window_titles;
            s.exit_when_done = settings.exit_with_roblox;
            s.deprioritize_background = settings.deprioritize_background;
            s.log(
                Level::Info,
                format!("MultiRoblox v{} started", env!("CARGO_PKG_VERSION")),
            );
            if let Ok(exe) = std::env::current_exe() {
                s.log(Level::Info, format!("Running from {}", exe.display()));
            }
            if !platform::SUPPORTED {
                s.log(
                    Level::Warn,
                    "Not running on Windows: preview mode with simulated Roblox instances.",
                );
            }
        }

        let tray_queue: TrayQueue = Default::default();
        let tray = match image::load_from_memory(include_bytes!("../assets/icon-32.png")) {
            Ok(img) => {
                let img = img.to_rgba8();
                let (w, h) = img.dimensions();
                match tray::install(
                    cc.egui_ctx.clone(),
                    tray_queue.clone(),
                    img.into_raw(),
                    w,
                    h,
                ) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        if platform::SUPPORTED {
                            monitor.log(Level::Warn, format!("Tray icon unavailable: {e}"));
                        }
                        None
                    }
                }
            }
            Err(e) => {
                monitor.log(Level::Warn, format!("Tray icon image failed to load: {e}"));
                None
            }
        };

        let mut settings = settings;
        if settings.start_with_windows {
            // Re-write the entry so it always points at wherever the exe lives now.
            if let Err(e) = platform::set_autostart(true) {
                monitor.log(
                    Level::Warn,
                    format!("Couldn't refresh the autostart entry: {e}"),
                );
            }
        } else if platform::autostart_enabled() {
            // An entry from an earlier install is still there; reflect reality in the UI.
            settings.start_with_windows = true;
        }

        {
            let q = tray_queue.clone();
            let ctx = cc.egui_ctx.clone();
            platform::spawn_show_listener(move || {
                q.lock().unwrap().push(TrayCommand::Show);
                ctx.request_repaint();
            });
        }

        let hidden = opts.start_hidden && tray.is_some();
        if opts.start_hidden && tray.is_none() {
            // No tray to come back from, so never start invisible.
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::Visible(true));
        }

        let roblox_exe = platform::find_roblox_player();
        match &roblox_exe {
            Some(p) => monitor.log(Level::Info, format!("Roblox client: {}", p.display())),
            None if platform::SUPPORTED => monitor.log(
                Level::Warn,
                "No RobloxPlayerBeta.exe found yet. Launches will go through the roblox:// handler instead.",
            ),
            None => {}
        }

        Self {
            join_input: settings.last_join_input.clone(),
            launch_count: settings.launch_count.clamp(1, 10),
            settings,
            settings_dirty: false,
            monitor,
            tray,
            tray_queue,
            tab: opts.tab,
            new_game_name: String::new(),
            new_game_link: String::new(),
            labels: HashMap::new(),
            really_quit: false,
            hidden,
            hide_hint_shown: false,
            logo,
            roblox_exe,
            toast: None,
            armed: None,
        }
    }

    // ----------------------------------------------------------------- actions

    fn toast(&mut self, text: impl Into<String>, color: Color32) {
        self.toast = Some(Toast {
            until: Instant::now() + Duration::from_secs(4),
            text: text.into(),
            color,
        });
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            return;
        }
        self.hidden = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        if !self.hide_hint_shown {
            self.hide_hint_shown = true;
            self.monitor.log(
                Level::Info,
                "Hidden to the tray. The lock stays held; left-click the tray icon to come back.",
            );
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.really_quit = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Open `count` Roblox windows, `delay_ms` apart, either on the home screen or in
    /// `link`'s game, then optionally tile them. Runs on its own thread.
    fn start_batch(
        &mut self,
        count: u32,
        delay_ms: u64,
        link: Option<String>,
        tile: bool,
        what: String,
    ) {
        let count = count.clamp(1, 10);
        if self.monitor.snapshot().lock != LockState::Held {
            self.toast(
                "The lock isn't held yet, so Roblox may just focus its existing window.",
                theme::WARN,
            );
        } else {
            let plural = if count == 1 { "" } else { "s" };
            self.toast(
                format!("Opening {count} window{plural}…"),
                theme::TEXT_MUTED,
            );
        }
        let monitor = self.monitor.clone();
        let via_handler = self.settings.use_protocol_handler;
        std::thread::spawn(move || {
            for i in 0..count {
                let result = match &link {
                    Some(l) => platform::open_deeplink(l, via_handler),
                    None => platform::launch_home(),
                };
                match result {
                    Ok(msg) => monitor.log(Level::Ok, format!("{what} {}/{count}: {msg}", i + 1)),
                    Err(e) => {
                        monitor.log(
                            Level::Error,
                            format!("{what} {}/{count} failed: {e}", i + 1),
                        );
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(400));
                monitor.poke();
                if i + 1 < count {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                }
            }
            if tile {
                // Windows need a moment to appear before they can be arranged.
                std::thread::sleep(Duration::from_secs(3));
                let hwnds: Vec<isize> = monitor
                    .snapshot()
                    .instances
                    .iter()
                    .filter_map(|i| i.hwnd)
                    .collect();
                if !hwnds.is_empty() {
                    match platform::tile_windows(&hwnds) {
                        Ok(n) => monitor.log(Level::Info, format!("Tiled {n} Roblox window(s)")),
                        Err(e) => monitor.log(Level::Error, e),
                    }
                }
            }
        });
        self.roblox_exe = platform::find_roblox_player();
    }

    fn launch(&mut self, count: u32) {
        let delay = self.settings.launch_delay_ms;
        self.start_batch(count, delay, None, false, "Launch".into());
    }

    fn join_game(&mut self, game: Game) {
        self.settings.remember_recent(game.clone());
        self.settings_dirty = true;
        self.start_batch(1, 0, Some(game.link), false, format!("Join {}", game.name));
    }

    /// Resolve whatever is in the Join box into a game, or toast why it can't be.
    fn game_from(&mut self, input: &str) -> Option<Game> {
        match parse_launch_target(input) {
            Ok(t) => Some(Game {
                name: describe_link(&t.deeplink),
                link: t.deeplink,
            }),
            Err(e) => {
                self.toast(e, theme::WARN);
                None
            }
        }
    }

    fn join(&mut self) {
        let input = self.join_input.clone();
        if let Some(game) = self.game_from(&input) {
            self.settings.last_join_input = input;
            self.join_game(game);
        }
    }

    fn save_game(&mut self, game: Game) {
        let name = game.name.clone();
        if self.settings.save_game(game) {
            self.settings_dirty = true;
            self.toast(format!("Saved {name} to Games."), theme::TEXT_MUTED);
        } else {
            self.toast("That game is already saved.", theme::TEXT_MUTED);
        }
    }

    fn remove_game(&mut self, index: usize) {
        let removed = self.settings.games.remove(index);
        // A preset pointing at a deleted game falls back to the Roblox home screen.
        for p in &mut self.settings.presets {
            if p.game.as_deref() == Some(removed.link.as_str()) {
                p.game = None;
            }
        }
        self.settings_dirty = true;
    }

    fn run_preset(&mut self, index: usize) {
        let Some(p) = self.settings.presets.get(index).cloned() else {
            return;
        };
        self.start_batch(
            p.count,
            p.delay_ms,
            p.game,
            p.tile,
            format!("Preset {}", p.name),
        );
    }

    fn kill(&mut self, inst: &Instance) {
        match platform::kill_process(inst.pid) {
            Ok(()) => {
                self.monitor.log(
                    Level::Info,
                    format!("Closed Roblox #{} (PID {})", inst.ordinal, inst.pid),
                );
                self.toast(
                    format!("Closed Roblox #{}", inst.ordinal),
                    theme::TEXT_MUTED,
                );
            }
            Err(e) => {
                self.monitor.log(Level::Error, e.clone());
                self.toast(e, theme::DANGER);
            }
        }
        self.monitor.poke();
    }

    fn kill_all(&mut self) {
        let snap = self.monitor.snapshot();
        if snap.instances.is_empty() {
            self.toast("No Roblox instances to close.", theme::TEXT_MUTED);
            return;
        }
        let mut closed = 0;
        for inst in &snap.instances {
            match platform::kill_process(inst.pid) {
                Ok(()) => closed += 1,
                Err(e) => self.monitor.log(Level::Error, e),
            }
        }
        self.monitor.log(
            Level::Info,
            format!(
                "Closed {closed} of {} Roblox instance(s)",
                snap.instances.len()
            ),
        );
        self.toast(
            format!("Closed {closed} Roblox instance(s)"),
            theme::TEXT_MUTED,
        );
        self.monitor.poke();
    }

    fn tile(&mut self, instances: &[Instance]) {
        let hwnds: Vec<isize> = instances.iter().filter_map(|i| i.hwnd).collect();
        if hwnds.is_empty() {
            self.toast("No Roblox windows to tile yet.", theme::TEXT_MUTED);
            return;
        }
        match platform::tile_windows(&hwnds) {
            Ok(n) => {
                self.monitor
                    .log(Level::Info, format!("Tiled {n} Roblox window(s)"));
                self.toast(format!("Tiled {n} window(s)."), theme::TEXT_MUTED);
            }
            Err(e) => {
                self.monitor.log(Level::Error, e.clone());
                self.toast(e, theme::DANGER);
            }
        }
    }

    fn focus(&mut self, inst: &Instance) {
        match inst.hwnd {
            Some(h) => {
                if let Err(e) = platform::focus_window(h) {
                    self.toast(e, theme::WARN);
                }
            }
            None => self.toast("That instance hasn't opened a window yet.", theme::WARN),
        }
    }

    /// A destructive button that needs a second click within three seconds.
    /// Returns true on the confirming click.
    fn confirm_button(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        label: &str,
        armed_label: &str,
        enabled: bool,
    ) -> bool {
        let armed = self
            .armed
            .as_ref()
            .is_some_and(|(k, until)| k == key && Instant::now() < *until);
        let text = if armed { armed_label } else { label };
        let clicked = ui
            .add_enabled_ui(enabled, |ui| {
                widgets::small_button(ui, text, ButtonKind::Danger)
            })
            .inner
            .clicked();
        if armed {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        if !clicked {
            return false;
        }
        if armed {
            self.armed = None;
            return true;
        }
        self.armed = Some((key.to_string(), Instant::now() + Duration::from_secs(3)));
        false
    }

    // --------------------------------------------------------------------- ui

    fn lock_readout(snap: &Snapshot) -> (String, Color32) {
        match (&snap.lock, snap.lock_since) {
            (LockState::Held, Some(since)) => (
                format!("Lock held {}", fmt_duration(since.elapsed())),
                theme::ACCENT,
            ),
            (LockState::Held, None) => ("Lock held".into(), theme::ACCENT),
            (LockState::Acquiring, _) => ("Taking the lock…".into(), theme::TEXT_DIM),
            (
                LockState::Blocked {
                    roblox_running: true,
                },
                _,
            ) => ("Roblox holds the lock".into(), theme::WARN),
            (
                LockState::Blocked {
                    roblox_running: false,
                },
                _,
            ) => ("Another app holds the lock".into(), theme::WARN),
            (LockState::Failed(_), _) => ("Lock error".into(), theme::DANGER),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if let Some(tex) = &self.logo {
                ui.add(
                    egui::Image::from_texture(tex)
                        .fit_to_exact_size(egui::vec2(28.0, 28.0))
                        .corner_radius(6),
                );
            }
            ui.label(
                RichText::new("MultiRoblox")
                    .size(17.0)
                    .family(theme::semibold())
                    .color(theme::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.tray.is_some()
                    && widgets::small_button(ui, "Hide to tray", ButtonKind::Ghost).clicked()
                {
                    self.hide_window(&ctx);
                }
                ui.add_space(8.0);
                let (text, color) = Self::lock_readout(snap);
                widgets::lamp(ui, &text, color);
            });
        });
    }

    /// Explains a lock that isn't held. Held and still-starting states need no words.
    fn lock_notice(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let (color, head, body): (Color32, &str, String) = match &snap.lock {
            LockState::Held | LockState::Acquiring => return,
            LockState::Blocked { roblox_running: true } => (
                theme::WARN,
                "Roblox got here first",
                "A Roblox client already owns the lock, so extra launches only focus that window. Close every Roblox window and MultiRoblox takes over by itself.".into(),
            ),
            LockState::Blocked { roblox_running: false } => (
                theme::WARN,
                "Another app owns the Roblox lock",
                "Probably a second multi-instance tool. Close it and MultiRoblox takes over by itself.".into(),
            ),
            LockState::Failed(e) => (theme::DANGER, "Couldn't create the lock", e.clone()),
        };
        let running = matches!(
            snap.lock,
            LockState::Blocked {
                roblox_running: true
            }
        );
        Frame::new()
            .stroke(Stroke::new(1.0, color))
            .corner_radius(CornerRadius::same(theme::PANEL_RADIUS))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width() - 150.0);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(head)
                                .size(14.5)
                                .family(theme::semibold())
                                .color(color),
                        );
                        ui.add(Label::new(widgets::muted(&body)).wrap());
                    });
                    if running {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, "Close all Roblox", ButtonKind::Danger).clicked()
                            {
                                self.kill_all();
                            }
                        });
                    }
                });
            });
        ui.add_space(14.0);
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for tab in Tab::ALL {
                let selected = tab == self.tab;
                let text = RichText::new(tab.label())
                    .size(14.0)
                    .family(if selected {
                        theme::semibold()
                    } else {
                        theme::medium()
                    })
                    .color(if selected {
                        theme::TEXT
                    } else {
                        theme::TEXT_MUTED
                    });
                let clicked = ui
                    .scope(|ui| {
                        let v = &mut ui.style_mut().visuals.widgets;
                        v.inactive.bg_stroke = Stroke::NONE;
                        v.hovered.bg_stroke = Stroke::NONE;
                        v.hovered.weak_bg_fill = theme::ROW_HOVER;
                        let mut b = egui::Button::new(text)
                            .corner_radius(CornerRadius::same(theme::RADIUS))
                            .min_size(egui::vec2(0.0, 36.0));
                        b = if selected {
                            b.fill(theme::ROW_HOVER)
                        } else {
                            b.frame_when_inactive(false)
                        };
                        ui.add(b)
                    })
                    .inner
                    .clicked();
                if clicked {
                    self.tab = tab;
                }
            }
        });
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.hyperlink_to(
                RichText::new(format!("GitHub · v{}", env!("CARGO_PKG_VERSION"))).size(12.0),
                env!("CARGO_PKG_REPOSITORY"),
            );
            ui.add(
                Label::new(widgets::small_dim(
                    "Community tool. Not affiliated with Roblox Corporation.",
                ))
                .wrap(),
            );
            if !platform::SUPPORTED && std::env::var_os("MULTIROBLOX_SCREENSHOT").is_none() {
                ui.label(
                    RichText::new("Preview build: simulated windows")
                        .size(12.0)
                        .color(theme::WARN),
                );
            }
        });
    }

    fn windows_page(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        // One bar to open windows...
        ui.horizontal(|ui| {
            if widgets::button(ui, "Launch window", ButtonKind::Primary).clicked() {
                self.launch(self.launch_count);
            }
            let before = self.launch_count;
            ui.add(
                egui::DragValue::new(&mut self.launch_count)
                    .range(1..=10)
                    .speed(0.05)
                    .prefix("× "),
            )
            .on_hover_text("How many windows one click opens");
            if self.launch_count != before {
                self.settings.launch_count = self.launch_count;
                self.settings_dirty = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = snap.instances.len();
                if self.confirm_button(ui, "close-all", "Close all", "Confirm close all", n > 0) {
                    self.kill_all();
                }
                let can_tile = snap.instances.iter().any(|i| i.hwnd.is_some());
                let tile = ui
                    .add_enabled_ui(can_tile, |ui| {
                        widgets::small_button(ui, "Tile windows", ButtonKind::Ghost)
                    })
                    .inner
                    .on_hover_text("Arrange every Roblox window in a grid on one monitor");
                if tile.clicked() {
                    self.tile(&snap.instances);
                }
            });
        });
        ui.add_space(8.0);

        // ...and one to join a game.
        let mut submit = false;
        let mut save = false;
        ui.horizontal(|ui| {
            let buttons_w = 150.0;
            let edit = TextEdit::singleline(&mut self.join_input)
                .hint_text("Join a game: place ID or roblox.com link")
                .desired_width(ui.available_width() - buttons_w - ui.spacing().item_spacing.x)
                .margin(Margin::symmetric(10, 8))
                .align(Align2::LEFT_CENTER);
            let resp = ui.add(edit);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Join a game")
            });
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if widgets::button(ui, "Join", ButtonKind::Ghost).clicked() {
                submit = true;
            }
            let empty = self.join_input.trim().is_empty();
            if ui
                .add_enabled_ui(!empty, |ui| widgets::button(ui, "Save", ButtonKind::Ghost))
                .inner
                .on_hover_text("Keep this game in the Games page")
                .clicked()
            {
                save = true;
            }
        });
        if submit {
            self.join();
        }
        if save {
            let input = self.join_input.clone();
            if let Some(game) = self.game_from(&input) {
                self.save_game(game);
            }
        }

        if !self.settings.presets.is_empty() {
            ui.add_space(6.0);
            let mut run = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(widgets::muted("Presets"));
                for (i, p) in self.settings.presets.iter().enumerate() {
                    let label = format!("{} · {}×", p.name, p.count);
                    if widgets::small_button(ui, &label, ButtonKind::Ghost).clicked() {
                        run = Some(i);
                    }
                }
            });
            if let Some(i) = run {
                self.run_preset(i);
            }
        }

        ui.add_space(18.0);
        let n = snap.instances.len();
        if n > 0 {
            ui.label(
                RichText::new(format!(
                    "{n} open · {} · {:.0}% CPU · peak {}",
                    fmt_bytes(snap.total_memory),
                    snap.total_cpu,
                    snap.peak_instances
                ))
                .size(12.5)
                .family(theme::mono())
                .color(theme::TEXT_MUTED),
            );
            ui.add_space(8.0);
        }
        self.window_list(ui, snap);
    }

    fn window_list(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let instances = &snap.instances;
        // Notes belong to a process; forget them once it exits.
        self.labels
            .retain(|pid, _| instances.iter().any(|i| i.pid == *pid));

        if instances.is_empty() {
            let (head, body) = match snap.lock {
                LockState::Acquiring => ("Taking the Roblox lock…", "This takes a second."),
                LockState::Held => (
                    "No windows yet",
                    "Press Launch window. While MultiRoblox holds the lock, every launch opens its own window.",
                ),
                _ => (
                    "Windows can't open side by side yet",
                    "The lock isn't held, so Roblox would reuse its existing window. See the notice above.",
                ),
            };
            ui.add_space(24.0);
            ui.label(
                RichText::new(head)
                    .size(16.0)
                    .family(theme::semibold())
                    .color(theme::TEXT),
            );
            ui.add(Label::new(widgets::muted(body)).wrap());
            if self.roblox_exe.is_none() && platform::SUPPORTED {
                ui.add_space(6.0);
                ui.add(
                    Label::new(widgets::small_dim(
                        "No RobloxPlayerBeta.exe found. Launches go through the roblox:// handler.",
                    ))
                    .wrap(),
                );
            }
            return;
        }

        const NUM: f32 = 52.0;
        const MEM: f32 = 88.0;
        const CPU: f32 = 56.0;
        const UP: f32 = 92.0;
        const ACTIONS: f32 = 132.0;
        const ROW_H: f32 = 58.0;
        let total_w = ui.available_width();
        let flex = (total_w - NUM - MEM - CPU - UP - ACTIONS - 58.0).max(110.0);

        fn cell(ui: &mut egui::Ui, w: f32, h: f32, add: impl FnOnce(&mut egui::Ui)) {
            ui.allocate_ui_with_layout(
                egui::vec2(w, h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(w);
                    ui.set_max_width(w);
                    add(ui);
                },
            );
            ui.add_space(8.0);
        }

        // Column captions.
        let (rect, _) = ui.allocate_exact_size(egui::vec2(total_w, 22.0), Sense::hover());
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (w, t) in [
                    (NUM, "No."),
                    (flex, "Window and note"),
                    (MEM, "Memory"),
                    (CPU, "CPU"),
                    (UP, "Uptime"),
                ] {
                    cell(ui, w, 22.0, |ui| {
                        ui.label(widgets::small_dim(t));
                    });
                }
            },
        );
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(1.0, theme::HAIRLINE),
        );

        let mut focus = None;
        let mut close = None;
        for inst in instances {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(total_w, ROW_H), Sense::hover());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme::ROW_HOVER);
            }
            ui.painter().hline(
                rect.x_range(),
                rect.bottom(),
                Stroke::new(1.0, theme::HAIRLINE),
            );
            let note = self.labels.entry(inst.pid).or_default();
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(rect.shrink2(egui::vec2(8.0, 0.0)))
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    cell(ui, NUM, ROW_H, |ui| {
                        ui.label(
                            RichText::new(format!("{:02}", inst.ordinal))
                                .size(22.0)
                                .family(theme::mono_medium())
                                .color(theme::TEXT),
                        );
                    });
                    cell(ui, flex, ROW_H, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let title = if inst.title.is_empty() {
                                "(no window yet)"
                            } else {
                                inst.title.as_str()
                            };
                            ui.add(
                                Label::new(
                                    RichText::new(title)
                                        .size(14.0)
                                        .family(theme::medium())
                                        .color(theme::TEXT),
                                )
                                .truncate(),
                            );
                            let edit = TextEdit::singleline(note)
                                .frame(Frame::NONE)
                                .hint_text("Add a note")
                                .font(egui::FontId::new(12.5, egui::FontFamily::Proportional))
                                .text_color(theme::TEXT_MUTED)
                                .desired_width(flex - 8.0);
                            let r = ui.add(edit);
                            r.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    true,
                                    "Note for this window",
                                )
                            });
                        });
                    });
                    cell(ui, MEM, ROW_H, |ui| {
                        ui.label(widgets::num(fmt_bytes(inst.memory)));
                    });
                    cell(ui, CPU, ROW_H, |ui| {
                        let color = if inst.cpu >= 50.0 {
                            theme::WARN
                        } else {
                            theme::TEXT
                        };
                        ui.label(
                            RichText::new(format!("{:.0}%", inst.cpu))
                                .size(13.0)
                                .family(theme::mono())
                                .color(color),
                        );
                    });
                    cell(ui, UP, ROW_H, |ui| {
                        ui.label(widgets::num(fmt_duration(inst.uptime)));
                    });
                    ui.allocate_ui_with_layout(
                        egui::vec2(ACTIONS, ROW_H),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if widgets::small_button(ui, "Close", ButtonKind::Danger).clicked() {
                                close = Some(inst.clone());
                            }
                            if widgets::small_button(ui, "Focus", ButtonKind::Ghost).clicked() {
                                focus = Some(inst.clone());
                            }
                        },
                    );
                },
            );
        }
        if let Some(i) = focus {
            self.focus(&i);
        }
        if let Some(i) = close {
            self.kill(&i);
        }
    }

    fn games_page(&mut self, ui: &mut egui::Ui) {
        widgets::section(
            ui,
            "Saved games",
            "Places you join often. Rename them, join in one click, or point a preset at one.",
        );
        ui.add_space(10.0);

        let mut add = false;
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.new_game_name)
                    .hint_text("Name (optional)")
                    .desired_width(160.0)
                    .margin(Margin::symmetric(10, 8)),
            );
            let w = ui.available_width() - 100.0 - ui.spacing().item_spacing.x;
            let r = ui.add(
                TextEdit::singleline(&mut self.new_game_link)
                    .hint_text("Place ID or roblox.com link")
                    .desired_width(w)
                    .margin(Margin::symmetric(10, 8)),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                add = true;
            }
            if widgets::button(ui, "Add game", ButtonKind::Ghost).clicked() {
                add = true;
            }
        });
        if add {
            let input = self.new_game_link.clone();
            if let Some(mut game) = self.game_from(&input) {
                if !self.new_game_name.trim().is_empty() {
                    game.name = self.new_game_name.trim().to_string();
                }
                self.save_game(game);
                self.new_game_name.clear();
                self.new_game_link.clear();
            }
        }
        ui.add_space(8.0);

        if self.settings.games.is_empty() {
            ui.label(widgets::muted(
                "Nothing saved yet. Add a game above, or press Save next to the Join box on Windows.",
            ));
        }
        let mut join = None;
        let mut remove = None;
        for i in 0..self.settings.games.len() {
            let link = self.settings.games[i].link.clone();
            ui.horizontal(|ui| {
                let r = ui.add(
                    TextEdit::singleline(&mut self.settings.games[i].name)
                        .desired_width(220.0)
                        .margin(Margin::symmetric(10, 6)),
                );
                if r.changed() {
                    self.settings_dirty = true;
                }
                ui.label(widgets::muted(&describe_link(&link)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.confirm_button(ui, &format!("game-{link}"), "Remove", "Confirm", true) {
                        remove = Some(i);
                    }
                    if widgets::small_button(ui, "Join", ButtonKind::Primary).clicked() {
                        join = Some(self.settings.games[i].clone());
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.remove_game(i);
        }
        if let Some(g) = join {
            self.join_game(g);
        }

        ui.add_space(22.0);
        widgets::section(ui, "Recent", "The last games you joined from this app.");
        ui.add_space(8.0);
        if self.settings.recent.is_empty() {
            ui.label(widgets::muted(
                "Nothing yet. Games you join from the Windows page show up here.",
            ));
        }
        let mut join = None;
        let mut save = None;
        for g in &self.settings.recent {
            ui.horizontal(|ui| {
                ui.add(Label::new(
                    RichText::new(&g.name)
                        .size(14.0)
                        .family(theme::medium())
                        .color(theme::TEXT),
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let saved = self.settings.games.iter().any(|s| s.link == g.link);
                    if ui
                        .add_enabled_ui(!saved, |ui| {
                            widgets::small_button(ui, "Save", ButtonKind::Ghost)
                        })
                        .inner
                        .clicked()
                    {
                        save = Some(g.clone());
                    }
                    if widgets::small_button(ui, "Join", ButtonKind::Ghost).clicked() {
                        join = Some(g.clone());
                    }
                });
            });
        }
        if let Some(g) = save {
            self.save_game(g);
        }
        if let Some(g) = join {
            self.join_game(g);
        }
    }

    fn presets_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            widgets::section(
                ui,
                "Presets",
                "One click opens several windows: how many, how far apart, which game, then tile.",
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, "New preset", ButtonKind::Ghost).clicked() {
                    self.settings.presets.push(Preset::default());
                    self.settings_dirty = true;
                }
            });
        });
        ui.add_space(10.0);

        if self.settings.presets.is_empty() {
            ui.label(widgets::muted(
                "No presets yet. Press New preset, for example 4 windows, 3 s apart, tiled.",
            ));
            return;
        }
        let mut run = None;
        let mut delete = None;
        for i in 0..self.settings.presets.len() {
            widgets::panel(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        TextEdit::singleline(&mut self.settings.presets[i].name)
                            .font(egui::FontId::new(15.0, theme::semibold()))
                            .desired_width(240.0)
                            .margin(Margin::symmetric(10, 6)),
                    );
                    if r.changed() {
                        self.settings_dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.confirm_button(
                            ui,
                            &format!("preset-{i}"),
                            "Delete",
                            "Confirm",
                            true,
                        ) {
                            delete = Some(i);
                        }
                        if widgets::small_button(ui, "Run", ButtonKind::Primary).clicked() {
                            run = Some(i);
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let games = self.settings.games.clone();
                    let p = &mut self.settings.presets[i];
                    let mut changed = false;
                    ui.label(widgets::muted("Windows"));
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.count).range(1..=10).speed(0.05))
                        .changed();
                    ui.add_space(10.0);
                    ui.label(widgets::muted("Delay"));
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut p.delay_ms)
                                .range(0..=20_000)
                                .speed(50)
                                .suffix(" ms"),
                        )
                        .changed();
                    ui.add_space(10.0);
                    ui.label(widgets::muted("Game"));
                    let current = match &p.game {
                        Some(link) => games
                            .iter()
                            .find(|g| &g.link == link)
                            .map_or_else(|| describe_link(link), |g| g.name.clone()),
                        None => "Roblox home".to_string(),
                    };
                    egui::ComboBox::from_id_salt(("preset-game", i))
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            changed |= ui
                                .selectable_value(&mut p.game, None, "Roblox home")
                                .changed();
                            for g in &games {
                                changed |= ui
                                    .selectable_value(&mut p.game, Some(g.link.clone()), &g.name)
                                    .changed();
                            }
                        });
                    ui.add_space(10.0);
                    ui.label(widgets::muted("Tile when done"));
                    changed |= widgets::toggle(ui, &mut p.tile).changed();
                    if changed {
                        self.settings_dirty = true;
                    }
                });
            });
            ui.add_space(8.0);
        }
        ui.add(
            Label::new(widgets::small_dim(
                "Roblox usually disconnects an account that joins a second game, so a preset with a game suits separate accounts. Roblox home has no such limit.",
            ))
            .wrap(),
        );
        if let Some(i) = delete {
            self.settings.presets.remove(i);
            self.settings_dirty = true;
        }
        if let Some(i) = run {
            self.run_preset(i);
        }
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        widgets::panel(ui, |ui| {
            widgets::section(
                ui,
                "Behaviour",
                "How MultiRoblox itself starts and stays out of your way.",
            );
            ui.add_space(10.0);

            let has_tray = self.tray.is_some();
            let mut v = self.settings.start_with_windows;
            if widgets::setting_row(
                ui,
                "Start with Windows",
                "Adds MultiRoblox to your startup apps. It starts hidden in the tray.",
                &mut v,
            ) {
                match platform::set_autostart(v) {
                    Ok(()) => {
                        self.settings.start_with_windows = v;
                        self.settings_dirty = true;
                        self.monitor.log(
                            Level::Info,
                            if v {
                                "Autostart enabled"
                            } else {
                                "Autostart disabled"
                            },
                        );
                    }
                    Err(e) => {
                        self.monitor.log(Level::Error, e.clone());
                        self.toast(e, theme::DANGER);
                    }
                }
            }
            widgets::divider(ui);

            let mut v = self.settings.start_minimized;
            let desc = if has_tray {
                "Don't show this window when the app starts; it waits in the tray."
            } else {
                "Needs the tray icon, which isn't available here."
            };
            ui.add_enabled_ui(has_tray, |ui| {
                if widgets::setting_row(ui, "Start minimised to the tray", desc, &mut v) {
                    self.settings.start_minimized = v;
                    self.settings_dirty = true;
                }
            });
            widgets::divider(ui);

            let mut v = self.settings.close_to_tray;
            let desc = if has_tray {
                "Closing the window keeps the lock alive in the background. Use Quit in the tray menu to exit."
            } else {
                "Needs the tray icon, which isn't available here."
            };
            ui.add_enabled_ui(has_tray, |ui| {
                if widgets::setting_row(ui, "Close button hides to the tray", desc, &mut v) {
                    self.settings.close_to_tray = v;
                    self.settings_dirty = true;
                }
            });
            widgets::divider(ui);

            let mut v = self.settings.always_on_top;
            if widgets::setting_row(
                ui,
                "Always on top",
                "Keep this window above other windows.",
                &mut v,
            ) {
                self.settings.always_on_top = v;
                self.settings_dirty = true;
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if v {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                }));
            }
            widgets::divider(ui);

            let mut v = self.settings.exit_with_roblox;
            if widgets::setting_row(
                ui,
                "Quit when the last Roblox closes",
                "Once every Roblox instance has exited, MultiRoblox exits too.",
                &mut v,
            ) {
                self.settings.exit_with_roblox = v;
                self.settings_dirty = true;
                self.monitor.shared.lock().unwrap().exit_when_done = v;
            }
        });
        ui.add_space(12.0);

        widgets::panel(ui, |ui| {
            widgets::section(ui, "Roblox", "How instances are launched and shown.");
            ui.add_space(10.0);

            let mut v = self.settings.tag_window_titles;
            if widgets::setting_row(
                ui,
                "Number the Roblox windows",
                "Renames windows to \"Roblox #1\", \"Roblox #2\", … so you can tell them apart in the taskbar.",
                &mut v,
            ) {
                self.settings.tag_window_titles = v;
                self.settings_dirty = true;
                self.monitor.shared.lock().unwrap().tag_titles = v;
                self.monitor.poke();
            }
            widgets::divider(ui);

            let mut v = self.settings.deprioritize_background;
            if widgets::setting_row(
                ui,
                "Lower priority of background instances",
                "The Roblox window you're playing keeps normal CPU priority; the others drop to below normal until you switch to them.",
                &mut v,
            ) {
                self.settings.deprioritize_background = v;
                self.settings_dirty = true;
                self.monitor.shared.lock().unwrap().deprioritize_background = v;
                self.monitor.poke();
            }
            widgets::divider(ui);

            let mut v = self.settings.use_protocol_handler;
            if widgets::setting_row(
                ui,
                "Join through the roblox:// handler",
                "Uses whatever handles Roblox links on your PC (Bloxstrap, Fishstrap, vanilla). Off = start RobloxPlayerBeta.exe directly.",
                &mut v,
            ) {
                self.settings.use_protocol_handler = v;
                self.settings_dirty = true;
            }
            widgets::divider(ui);

            ui.horizontal(|ui| {
                ui.set_min_height(48.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new("Launch delay")
                            .size(14.0)
                            .family(theme::medium())
                            .color(theme::TEXT),
                    );
                    ui.label(widgets::muted(
                        "Pause between launches when starting several instances at once.",
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let before = self.settings.launch_delay_ms;
                    ui.add(
                        egui::DragValue::new(&mut self.settings.launch_delay_ms)
                            .range(0..=20_000)
                            .speed(50)
                            .suffix(" ms"),
                    );
                    if before != self.settings.launch_delay_ms {
                        self.settings_dirty = true;
                    }
                });
            });
        });
        ui.add_space(12.0);

        widgets::panel(ui, |ui| {
            widgets::section(ui, "Storage", "Where things live.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new("Settings file")
                            .size(14.0)
                            .family(theme::medium())
                            .color(theme::TEXT),
                    );
                    ui.add(
                        Label::new(
                            RichText::new(Settings::path().display().to_string())
                                .size(12.0)
                                .monospace()
                                .color(theme::TEXT_MUTED),
                        )
                        .truncate(),
                    );
                    ui.label(widgets::small_dim(
                        "Also holds your saved games, recents and presets. Reset keeps those.",
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.confirm_button(ui, "reset", "Reset options", "Confirm reset", true) {
                        let had_autostart = self.settings.start_with_windows;
                        self.settings.reset_options();
                        if had_autostart {
                            let _ = platform::set_autostart(false);
                        }
                        self.launch_count = 1;
                        self.settings_dirty = true;
                        {
                            let mut s = self.monitor.shared.lock().unwrap();
                            s.tag_titles = false;
                            s.exit_when_done = false;
                            s.deprioritize_background = false;
                        }
                        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
                        self.toast("Options reset to defaults.", theme::TEXT_MUTED);
                    }
                    if widgets::small_button(ui, "Open folder", ButtonKind::Ghost).clicked() {
                        let dir = Settings::dir();
                        let _ = std::fs::create_dir_all(&dir);
                        if let Err(e) = platform::shell_open(&dir.display().to_string()) {
                            self.toast(e, theme::WARN);
                        }
                    }
                });
            });
        });
    }

    fn log_tab(&mut self, ui: &mut egui::Ui) {
        let entries: Vec<_> = self
            .monitor
            .shared
            .lock()
            .unwrap()
            .log
            .iter()
            .cloned()
            .collect();
        ui.horizontal(|ui| {
            widgets::section(
                ui,
                "Activity log",
                &format!("{} entries · newest at the bottom", entries.len()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::small_button(ui, "Clear", ButtonKind::Ghost).clicked() {
                    self.monitor.shared.lock().unwrap().log.clear();
                }
                if widgets::small_button(ui, "Copy", ButtonKind::Ghost).clicked() {
                    let text: String = entries
                        .iter()
                        .map(|e| {
                            format!(
                                "{} [{:?}] {}\n",
                                e.time.format("%Y-%m-%d %H:%M:%S"),
                                e.level,
                                e.text
                            )
                        })
                        .collect();
                    ui.ctx().copy_text(text);
                    self.toast("Log copied to the clipboard.", theme::TEXT_MUTED);
                }
            });
        });
        ui.add_space(10.0);
        let max_h = (ui.available_height() - 8.0).max(240.0);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(max_h)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for e in &entries {
                    let (word, color) = match e.level {
                        Level::Info => ("info", theme::TEXT_DIM),
                        Level::Ok => ("ok", theme::ACCENT),
                        Level::Warn => ("warn", theme::WARN),
                        Level::Error => ("error", theme::DANGER),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(e.time.format("%H:%M:%S").to_string())
                                .size(12.0)
                                .monospace()
                                .color(theme::TEXT_DIM),
                        );
                        ui.add_sized(
                            [40.0, 16.0],
                            Label::new(RichText::new(word).size(12.0).monospace().color(color)),
                        );
                        ui.add(
                            Label::new(RichText::new(&e.text).size(13.0).color(theme::TEXT)).wrap(),
                        );
                    });
                }
                if entries.is_empty() {
                    ui.label(widgets::muted("Nothing logged yet."));
                }
            });
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.toast else { return };
        if Instant::now() >= t.until {
            self.toast = None;
            return;
        }
        let (text, color) = (t.text.clone(), t.color);
        egui::Area::new(Id::unique("toast"))
            .anchor(Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .order(Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, color))
                    .corner_radius(CornerRadius::same(theme::RADIUS))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.add(
                            Label::new(RichText::new(text).size(13.5).color(theme::TEXT)).wrap(),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(150));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let commands: Vec<TrayCommand> = std::mem::take(&mut *self.tray_queue.lock().unwrap());
        for cmd in commands {
            match cmd {
                TrayCommand::Show => self.show_window(ctx),
                TrayCommand::Launch => self.launch(1),
                TrayCommand::KillAll => self.kill_all(),
                TrayCommand::Quit => self.quit(ctx),
            }
        }
        if self.monitor.shared.lock().unwrap().exit_requested {
            self.quit(ctx);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.really_quit
            && self.settings.close_to_tray
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            if let Err(e) = self.settings.save() {
                self.monitor
                    .log(Level::Error, format!("Couldn't save settings: {e}"));
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let snap = self.monitor.snapshot();

        egui::Panel::top("top_bar")
            .frame(
                Frame::new()
                    .fill(theme::SURFACE)
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| self.top_bar(ui, &snap));
        egui::Panel::left("rail")
            .resizable(false)
            .exact_size(176.0)
            .frame(Frame::new().fill(theme::SURFACE).inner_margin(Margin {
                left: 12,
                right: 12,
                top: 8,
                bottom: 14,
            }))
            .show(ui, |ui| self.rail(ui));
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.lock_notice(ui, &snap);
                        match self.tab {
                            Tab::Windows => self.windows_page(ui, &snap),
                            Tab::Games => self.games_page(ui),
                            Tab::Presets => self.presets_page(ui),
                            Tab::Settings => self.settings_tab(ui),
                            Tab::Log => self.log_tab(ui),
                        }
                    });
            });

        self.draw_toast(&ctx);
        if !self.hidden {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}
