//! Player path, look, behaviour, shortcuts and the settings file.

use crate::app;
use crate::backend::{Notice, PlayerStatus};
use crate::components::form::{self, Choice};
use crate::components::{Button, badge, icons, panel};
use crate::config::{self, Density};
use crate::redact;
use crate::state::{Modal, Ui};
use crate::theme::{Tone, row_height, theme};
use crate::views::Room;
use rune::{Cx, El, OpenUrlError, Tx, col, row, text};
use std::path::Path;

const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const DENSITIES: [Density; 2] = [Density::Compact, Density::Comfortable];

/// What `app::on_key` answers to. A test keeps the two the same.
const SHORTCUTS: [(&[&str], &str); 4] = [
    (
        &["Ctrl", "F"],
        "Search the clients, or the log on the Diagnostics & logs page",
    ),
    (&["F5"], "Refresh the client list"),
    (&["Ctrl", "`"], "Open or close the log drawer"),
    (
        &["Esc"],
        "Close whatever is on top, or uncheck the checked rows",
    ),
];

pub fn view(s: &Ui, cx: &mut Cx<Ui>, room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "settings-page",
        panel::page_header("Settings", "Changes are saved right away.", Vec::new()),
        vec![
            section(
                room,
                "Roblox player",
                "The program your launches start.",
                player(s),
            ),
            section(
                room,
                "Appearance",
                "",
                appearance(s, cx.system_reduced_motion()),
            ),
            section(room, "Starting and closing", "", behaviour(s)),
            section(room, "Roblox windows", "", clients(s)),
            section(
                room,
                "Shortcuts",
                "They work on every page. While a dialog is open, only Esc does.",
                shortcuts(),
            ),
            section(
                room,
                "Settings file",
                "Holds your profiles and recent places too.",
                file(),
            ),
            section(room, "Updates and about", "", about(room)),
        ],
    )
}

fn side_by_side(room: Room) -> bool {
    room.content() >= 900.0
}

/// What a group is about on the left and its controls on the right, or below in a small window.
fn section(room: Room, title: &str, detail: &str, body: El) -> El {
    let t = theme();
    let detail = (!detail.is_empty()).then(|| {
        text(detail)
            .font(t.ty.small)
            .color(t.c.text_secondary)
            .wrap()
    });
    let heading = col()
        .gap(2.0)
        .child(
            text(title)
                .role("heading")
                .font(t.ty.heading)
                .color(t.c.text_primary)
                .wrap(),
        )
        .children(detail);
    if !side_by_side(room) {
        return col()
            .w_full()
            .gap(t.space.sm)
            .child(heading.w_full().pt(t.space.sm))
            .child(body);
    }
    row()
        .w_full()
        .gap(t.space.xxl)
        .items_start()
        // Lines the title up with the first row's name.
        .child(heading.w(184.0).pt(10.0))
        .child(col().grow(1.0).shrink().min_w(0.0).child(body))
}

/// Rows on one surface with lines between them.
fn rows(rows: Vec<El>) -> El {
    let t = theme();
    let mut surface = panel::surface();
    for (i, content) in rows.into_iter().enumerate() {
        if i > 0 {
            surface = surface.child(panel::divider());
        }
        surface = surface.child(col().w_full().px(t.space.lg).py(t.space.md).child(content));
    }
    surface
}

/// The badge, what it means for launches, and the player it is about.
fn player_status(status: Option<&PlayerStatus>) -> (El, &'static str, Option<&Path>) {
    match status {
        None => (
            badge::pill(Tone::Stopped, "Checking", true),
            "Looking for the installed player.",
            None,
        ),
        Some(PlayerStatus::Chosen(path)) => (
            badge::icon_pill(Tone::Running, &icons::CHECK, "Chosen by you"),
            "Used for every launch, except by profiles with their own player. Choose it again if a Roblox update moves it.",
            Some(path),
        ),
        Some(PlayerStatus::ChosenMissing(path)) => (
            badge::icon_pill(Tone::Failed, &icons::WARNING, "File not found"),
            "The player you chose is gone, probably because Roblox updated, so launches fail. Choose it again or find it automatically.",
            Some(path),
        ),
        Some(PlayerStatus::Found(path)) => (
            badge::icon_pill(Tone::Running, &icons::CHECK, "Found automatically"),
            "The newest player in the usual install folders. After a Roblox update, the new one is used.",
            Some(path),
        ),
        Some(PlayerStatus::HandlerOnly) => (
            badge::icon_pill(
                Tone::Launching,
                &icons::EXTERNAL,
                "Through the link handler",
            ),
            "RobloxPlayerBeta.exe isn't in the usual folders, so launches go to whatever opens Roblox links on this PC. Extra arguments from profiles don't reach it.",
            None,
        ),
        Some(PlayerStatus::Missing) => (
            badge::icon_pill(Tone::Failed, &icons::ERROR, "Not found"),
            "Install Roblox, or choose RobloxPlayerBeta.exe if it is in an unusual folder. Launches fail until then.",
            None,
        ),
    }
}

fn player(s: &Ui) -> El {
    let t = theme();
    let chosen = s.config.client.exe.is_some();
    let (badge, meaning, path) = player_status(s.player.as_ref());
    let stuck = matches!(
        s.player,
        Some(PlayerStatus::ChosenMissing(_) | PlayerStatus::Missing)
    );

    let choose = Button::new("Choose player")
        .key("choose-player")
        .icon(&icons::FOLDER);
    let choose = if stuck { choose.primary() } else { choose };
    let find = Button::new("Find automatically")
        .key("find-player")
        .icon(&icons::SEARCH)
        .blocked((!chosen).then_some("No player is chosen, so this is already on"))
        .on_press(|s, tx| s.change(|config| config.client.exe = None, tx));

    let path = path.map(|path| {
        let shown = path.display().to_string();
        panel::copyable("copy-player", "player path", &redact::line(&shown))
    });
    let status = col()
        .w_full()
        .gap(t.space.sm)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(t.space.lg)
                .child(badge.key("player-status").role("status"))
                .child(
                    row()
                        .gap(t.space.sm)
                        .child(choose.on_press(Ui::choose_player))
                        .child(find),
                ),
        )
        .children(path)
        .child(
            text(meaning)
                .font(t.ty.small)
                .color(t.c.text_secondary)
                .wrap(),
        );

    let handler_only = s.player == Some(PlayerStatus::HandlerOnly);
    let fixed = if chosen {
        Some("The player you chose opens games itself. Find it automatically to use the handler.")
    } else if handler_only {
        Some("On because there is no player to start instead.")
    } else {
        None
    };

    rows(vec![
        status,
        form::toggle(
            "protocol-handler",
            "Open games through the roblox:// handler",
            "Game links go to the program set up for them on this PC, which keeps Bloxstrap and similar launchers working. When this is off, MultiRoblox starts the player itself.",
            !chosen && (s.config.client.use_protocol_handler || handler_only),
            fixed,
            |s, on, tx| s.change(|config| config.client.use_protocol_handler = on, tx),
        ),
    ])
}

fn appearance(s: &Ui, system_still: bool) -> El {
    let look = &s.config.interface;
    let density = form::choices(
        "density",
        "Row density",
        &[
            Choice::new("Compact").icon(&icons::ROWS_COMPACT),
            Choice::new("Comfortable").icon(&icons::ROWS_COMFORTABLE),
        ],
        DENSITIES
            .iter()
            .position(|density| *density == look.density)
            .unwrap_or_default(),
        |s, i, tx| {
            if let Some(density) = DENSITIES.get(i) {
                s.change(|config| config.interface.density = *density, tx);
            }
        },
    );
    let [compact, comfortable] = DENSITIES.map(row_height);
    rows(vec![
        form::setting(
            "Row density",
            &format!(
                "Compact rows are {compact} px high instead of {comfortable}, so more clients fit on the screen."
            ),
            density,
        ),
        form::toggle(
            "fold-rail",
            "Fold the navigation",
            "Shows only the icons, which leaves more room for the page. A small window always folds it.",
            look.rail_collapsed,
            None,
            |s, on, tx| s.change(|config| config.interface.rail_collapsed = on, tx),
        ),
        form::toggle(
            "reduce-motion",
            "Reduce motion",
            "Everything changes at once instead of moving or fading. Always on while animation effects are off in Windows.",
            look.reduce_motion || system_still,
            system_still.then_some("On because animation effects are switched off in Windows."),
            |s, on, tx| s.change(|config| config.interface.reduce_motion = on, tx),
        ),
        form::toggle(
            "always-on-top",
            "Keep the window on top",
            "MultiRoblox stays above other windows, including Roblox.",
            look.always_on_top,
            None,
            |s, on, tx| s.change(|config| config.interface.always_on_top = on, tx),
        ),
    ])
}

fn behaviour(s: &Ui) -> El {
    let does = &s.config.behaviour;
    let autostart = s.features().autostart;
    let no_tray = s.tray_error.is_some().then_some(
        "Off because Windows didn't show the tray icon. Restart MultiRoblox to try again.",
    );
    rows(vec![
        form::toggle(
            "start-with-windows",
            "Start with Windows",
            "MultiRoblox starts when you sign in and waits in the tray.",
            does.start_with_windows,
            (!autostart).then_some("Only works on Windows. This build simulates it."),
            |s, on, tx| s.change(|config| config.behaviour.start_with_windows = on, tx),
        ),
        form::toggle(
            "start-minimized",
            "Start minimized",
            "Starts as a tray icon, without a window. Click the icon to open it.",
            does.start_minimized && no_tray.is_none(),
            no_tray,
            |s, on, tx| s.change(|config| config.behaviour.start_minimized = on, tx),
        ),
        form::toggle(
            "close-to-tray",
            "Close to the tray",
            "The close button only hides the window, so the Roblox lock stays held. Quit from the tray menu.",
            s.stays_in_tray(),
            no_tray,
            |s, on, tx| s.change(|config| config.behaviour.close_to_tray = on, tx),
        ),
        form::toggle(
            "quit-with-roblox",
            "Quit when the last client closes",
            "MultiRoblox quits by itself once every Roblox client has closed.",
            does.quit_with_roblox,
            None,
            |s, on, tx| s.change(|config| config.behaviour.quit_with_roblox = on, tx),
        ),
    ])
}

fn clients(s: &Ui) -> El {
    let does = &s.config.behaviour;
    rows(vec![
        form::toggle(
            "number-windows",
            "Number the Roblox windows",
            "Names them Roblox #1, Roblox #2 and so on, so you can tell them apart in the taskbar.",
            does.number_windows,
            None,
            |s, on, tx| s.change(|config| config.behaviour.number_windows = on, tx),
        ),
        form::toggle(
            "lower-priority",
            "Lower the priority of background clients",
            "The client you are playing keeps normal CPU priority. The others get less until you switch to them.",
            does.lower_background_priority,
            None,
            |s, on, tx| s.change(|config| config.behaviour.lower_background_priority = on, tx),
        ),
    ])
}

fn shortcuts() -> El {
    let t = theme();
    let lines = SHORTCUTS.iter().map(|(keys, does)| {
        row()
            .w_full()
            .gap(t.space.lg)
            .center_y()
            .child(row().w(88.0).child(form::keycaps(keys)))
            .child(
                text(*does)
                    .font(t.ty.body)
                    .color(t.c.text_primary)
                    .shrink()
                    .wrap(),
            )
    });
    panel::surface().child(
        col()
            .w_full()
            .padding(t.space.lg)
            .gap(t.space.sm)
            .children(lines),
    )
}

fn file() -> El {
    let t = theme();
    let path = config::file().display().to_string();
    let place = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text("Location").font(t.ty.label).color(t.c.text_primary))
        .child(panel::copyable(
            "copy-settings-path",
            "settings path",
            &redact::line(&path),
        ))
        .child(
            text(format!("Schema version {}", config::SCHEMA_VERSION))
                .font(t.ty.small)
                .color(t.c.text_secondary),
        );
    let open = Button::new("Open config folder")
        .key("open-config-folder")
        .icon(&icons::FOLDER)
        .on_press(Ui::open_config_folder);
    let reset = Button::new("Reset to defaults")
        .key("reset-settings")
        .on_press(|s, _| s.modal = Some(Modal::ResetSettings));
    rows(vec![
        row()
            .w_full()
            .gap(t.space.lg)
            .center_y()
            .child(place)
            .child(open),
        form::setting(
            "Default settings",
            "Puts back every option here and under Queue & rules. Your profiles and recent places stay.",
            reset,
        ),
    ])
}

fn about(room: Room) -> El {
    let t = theme();
    let line = |words: &str| {
        text(words)
            .font(t.ty.small)
            .color(t.c.text_secondary)
            .wrap()
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(t.space.xs)
        .child(
            text(format!("{} {}", app::NAME, env!("CARGO_PKG_VERSION")))
                .font(t.ty.label)
                .color(t.c.text_primary),
        )
        .child(line(
            "It never looks for updates by itself and sends nothing over the internet.",
        ))
        .child(line(
            "Community tool. Not affiliated with Roblox Corporation.",
        ));
    row()
        .w_full()
        .gap(t.space.lg)
        .center_y()
        // Level with the group's title beside it.
        .pt(if side_by_side(room) { 11.0 } else { 0.0 })
        .child(words)
        .child(
            Button::new("Check releases on GitHub")
                .key("open-releases")
                .icon(&icons::EXTERNAL)
                .on_press(open_releases),
        )
}

fn open_releases(s: &mut Ui, tx: &mut Tx) {
    let asked = tx.open_url_then(RELEASES, releases_opened);
    releases_opened(s, asked, tx);
}

fn releases_opened(s: &mut Ui, result: Result<(), OpenUrlError>, tx: &mut Tx) {
    if result.is_err() {
        let words = format!("No browser opened. The releases are at {RELEASES}");
        s.toasts.push(Notice::Warning(words), tx.clock());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{click, open, press, rect, sent, settle, shows};
    use crate::backend::{Features, SystemInfo, UiCommand, UiEvent};
    use crate::config::Config;
    use crate::state::{Drawer, Page};
    use crate::worker::WorkerEnd;
    use rune::{Key, KeyEvent, Mods, Runtime};
    use std::path::PathBuf;

    /// Tall enough to show the whole page at once.
    const TALL: (f32, f32) = (1180.0, 2000.0);

    fn exe() -> PathBuf {
        r"C:\Users\someone\AppData\Local\Roblox\Versions\version-1\RobloxPlayerBeta.exe".into()
    }

    fn page(size: (f32, f32), setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        open(size, |s| {
            s.page = Page::Settings;
            s.player = Some(PlayerStatus::Found(exe()));
            setup(s);
        })
    }

    fn says(rt: &Runtime<Ui>, words: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)))
    }

    /// What the worker is sent when `edit` is the only change to `config`.
    fn saves(mut config: Config, edit: impl FnOnce(&mut Config)) -> [UiCommand; 1] {
        edit(&mut config);
        [UiCommand::Configure(Box::new(config))]
    }

    /// Clicks the words beside a switch.
    fn click_words(rt: &mut Runtime<Ui>, switch: &str) {
        let [x, y, _, height] = rect(rt, switch);
        let (x, y) = (x - 100.0, y + height / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    #[test]
    fn every_switch_changes_only_its_own_setting() {
        type Flip = fn(&mut Config);
        let switches: [(&str, Flip); 10] = [
            ("protocol-handler", |c| {
                c.client.use_protocol_handler ^= true
            }),
            ("fold-rail", |c| c.interface.rail_collapsed ^= true),
            ("reduce-motion", |c| c.interface.reduce_motion ^= true),
            ("always-on-top", |c| c.interface.always_on_top ^= true),
            ("start-with-windows", |c| {
                c.behaviour.start_with_windows ^= true;
            }),
            ("start-minimized", |c| c.behaviour.start_minimized ^= true),
            ("close-to-tray", |c| c.behaviour.close_to_tray ^= true),
            ("quit-with-roblox", |c| c.behaviour.quit_with_roblox ^= true),
            ("number-windows", |c| c.behaviour.number_windows ^= true),
            ("lower-priority", |c| {
                c.behaviour.lower_background_priority ^= true;
            }),
        ];
        let (mut rt, end) = page(TALL, |_| {});
        for (key, flip) in switches {
            let before = Config::default();
            click(&mut rt, key);
            assert_eq!(sent(&end), saves(before.clone(), flip), "{key}");
            click_words(&mut rt, key);
            assert_eq!(sent(&end), saves(before, |_| {}), "back again: {key}");
        }
    }

    #[test]
    fn a_blocked_switch_says_why_and_changes_nothing() {
        let (mut rt, end) = page(TALL, |s| {
            s.config.client.exe = Some(exe());
            s.tray_error = Some("no notification area".into());
            let features = Features {
                simulated: true,
                tiling: true,
                autostart: false,
            };
            let system = SystemInfo {
                elevated: false,
                features,
            };
            s.apply(UiEvent::System(system), 0.0);
        });
        rt.set_system_reduced_motion(true);
        settle(&mut rt);
        for (key, why) in [
            ("protocol-handler", "The player you chose opens games"),
            ("start-with-windows", "Only works on Windows"),
            ("start-minimized", "didn't show the tray icon"),
            ("close-to-tray", "didn't show the tray icon"),
            ("reduce-motion", "switched off in Windows"),
        ] {
            assert!(says(&rt, why), "{key}");
            click(&mut rt, key);
            click_words(&mut rt, key);
            assert_eq!(sent(&end), [], "{key}");
        }
    }

    #[test]
    fn row_density_is_a_choice_of_two() {
        let (mut rt, end) = page(TALL, |_| {});
        for (name, density) in [
            ("Compact", Density::Compact),
            ("Comfortable", Density::Comfortable),
        ] {
            rt.click_by_role_in("density", "radio", name);
            settle(&mut rt);
            let expected = saves(Config::default(), |c| c.interface.density = density);
            assert_eq!(sent(&end), expected);
        }
    }

    #[test]
    fn the_player_card_explains_every_state() {
        let states = [
            (None, "Looking for the installed player"),
            (Some(PlayerStatus::Chosen(exe())), "Chosen by you"),
            (Some(PlayerStatus::ChosenMissing(exe())), "so launches fail"),
            (Some(PlayerStatus::Found(exe())), "Found automatically"),
            (
                Some(PlayerStatus::HandlerOnly),
                "On because there is no player to start instead",
            ),
            (Some(PlayerStatus::Missing), "Install Roblox, or choose"),
        ];
        for (player, words) in states {
            let chosen = matches!(
                player,
                Some(PlayerStatus::Chosen(_) | PlayerStatus::ChosenMissing(_))
            );
            let found = matches!(player, Some(PlayerStatus::Found(_)));
            let (mut rt, end) = page(crate::app::MIN_SIZE, |s| {
                s.config.client.exe = chosen.then(exe);
                s.player = player;
            });
            assert!(says(&rt, words), "{words}");
            assert_eq!(shows(&rt, "copy-player"), chosen || found, "{words}");
            assert_eq!(rt.a11y_audit(), [], "{words}");
            let [left, _, width, _] = rect(&rt, "player-status");
            assert!(left + width < rect(&rt, "choose-player")[0], "{words}");

            // Only a chosen player can be given up for the one MultiRoblox finds.
            click(&mut rt, "find-player");
            let expected: Vec<UiCommand> = if chosen {
                saves(Config::default(), |_| {}).into()
            } else {
                Vec::new()
            };
            assert_eq!(sent(&end), expected, "{words}");
        }
    }

    #[test]
    fn choosing_a_player_saves_its_path() {
        let (mut rt, end) = page(TALL, |_| {});
        click(&mut rt, "choose-player");
        assert_eq!(sent(&end), []);
        rt.resolve_file_dialog(Some(exe()))
            .expect("the button asks for a file");
        settle(&mut rt);
        let expected = saves(Config::default(), |c| c.client.exe = Some(exe()));
        assert_eq!(sent(&end), expected);
    }

    #[test]
    fn copied_paths_leave_out_the_user_name() {
        let (mut rt, _end) = page(TALL, |_| {});
        for (key, file) in [
            ("copy-player", r"\RobloxPlayerBeta.exe"),
            ("copy-settings-path", "settings.json"),
        ] {
            click(&mut rt, key);
            let copied = rt.take_copy_request().expect("something was copied");
            let copied = copied.content().text().to_owned();
            assert!(copied.ends_with(file), "{copied}");
            assert_eq!(copied, redact::line(&copied));
            assert!(says(&rt, &copied));
        }
    }

    #[test]
    fn the_other_buttons_do_what_they_say() {
        let (mut rt, end) = page(TALL, |_| {});
        click(&mut rt, "open-config-folder");
        assert_eq!(sent(&end), [UiCommand::OpenConfigFolder]);
        click(&mut rt, "open-releases");
        assert_eq!(
            rt.take_url_requests(),
            ["https://github.com/zewj/MultiRoblox/releases"]
        );
        click(&mut rt, "reset-settings");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::ResetSettings))));
        assert_eq!(sent(&end), [], "the dialog has to be confirmed first");
    }

    #[test]
    fn a_browser_that_does_not_open_leaves_the_address() {
        let (mut rt, _end) = page(TALL, |_| {});
        rt.update(|s, tx| {
            let failed = Err(OpenUrlError::Failed("no browser".into()));
            releases_opened(s, failed, tx);
            let [toast] = s.toasts.list() else {
                panic!("nothing was said");
            };
            assert!(matches!(&toast.notice, Notice::Warning(words) if words.contains(RELEASES)));
        });
    }

    #[test]
    fn tab_reaches_every_control_and_scrolls_to_it() {
        let (mut rt, _end) = page(crate::app::MIN_SIZE, |_| {});
        let mut reached = Vec::new();
        for _ in 0..60 {
            press(&mut rt, Key::Tab);
            let Some(at) = rt.elements().into_iter().find(|e| e.focused) else {
                continue;
            };
            let key = at.key.unwrap_or(at.path);
            assert!(at.visible[3] >= at.rect[3] - 0.5, "{key} is out of sight");
            reached.push(key);
        }
        for key in [
            "choose-player",
            "copy-player",
            "protocol-handler",
            "fold-rail",
            "always-on-top",
            "start-with-windows",
            "lower-priority",
            "copy-settings-path",
            "open-config-folder",
            "reset-settings",
            "open-releases",
        ] {
            assert!(reached.iter().any(|k| k == key), "{key}: {reached:?}");
        }
    }

    fn key(caps: &[&str]) -> Key {
        match caps {
            ["Esc"] => Key::Escape,
            ["Ctrl", key] => Key::Command(key.to_lowercase().parse().expect("one character")),
            [key] => Key::Function(key.trim_start_matches('F').parse().expect("F1 to F24")),
            _ => panic!("{caps:?} isn't a shortcut"),
        }
    }

    #[test]
    fn the_shortcut_table_is_what_the_window_answers_to() {
        let listed = SHORTCUTS.map(|(caps, _)| key(caps));
        let mut keys: Vec<Key> = (' '..='~').map(Key::Command).collect();
        keys.extend((1..=24).map(Key::Function));
        keys.extend([Key::Escape, Key::Enter, Key::Tab, Key::Delete, Key::Insert]);
        keys.extend([Key::Home, Key::End, Key::PageUp, Key::PageDown]);
        let (mut rt, _end) = page(TALL, |_| {});
        for key in keys {
            let cmd = matches!(key, Key::Command(_));
            let expected = listed.contains(&key);
            let event = KeyEvent {
                key,
                mods: Mods {
                    cmd,
                    ..Mods::default()
                },
            };
            rt.update(|s, tx| {
                // So that Esc has something to close.
                s.drawer = Drawer::Open;
                assert_eq!(app::on_key(s, &event, tx), expected, "{:?}", event.key);
            });
        }
    }
}
