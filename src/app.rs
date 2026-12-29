//! The window: bar, rail, page, drawer and dialogs around the current state, and the shortcuts.

use crate::components::modal;
use crate::motion::SPRING_LAYOUT;
use crate::state::{Drawer, Modal, Page, Ui};
use crate::theme::{FONT_FAMILIES, FONTS, theme};
use crate::views::{
    CLIENT_SEARCH, LOG_SEARCH, Room, confirm, diagnostics, drawer, error_inspector, inspector,
    instances, launch, profile_editor, profiles, queue, rail, settings, toasts, top_bar,
};
use rune::{AppSpec, Cursor, Cx, El, Key, KeyEvent, Tx, col, row};
use rune_kit::{TooltipAppearance, TooltipStyle};

pub const NAME: &str = "MultiRoblox";
const SIZE: (f32, f32) = (1180.0, 760.0);
pub const MIN_SIZE: (f32, f32) = (800.0, 560.0);

pub fn spec() -> AppSpec<Ui> {
    AppSpec {
        min_size: Some(MIN_SIZE),
        fonts: FONTS,
        families: FONT_FAMILIES,
        poll: Some(Ui::poll),
        on_key: Some(on_key),
        ..AppSpec::without_init(NAME, SIZE, view)
    }
}

pub fn view(s: &Ui, cx: &mut Cx<Ui>) -> El {
    let t = theme();
    let still = s.config.interface.reduce_motion || cx.system_reduced_motion();
    cx.reduced_motion(still);
    cx.foreground(t.c.text_primary);
    cx.focus_ring(2.0, 1.0, t.c.border_focus);
    cx.press_on_return();
    cx.press_cursor(Cursor::Pointer);
    cx.disabled_cursor(Cursor::NotAllowed);
    let tooltip = TooltipStyle::from_kit(&t.kit, TooltipAppearance::Large)
        .font(t.ty.small)
        .padding(10.0, 7.0)
        .max_width(280.0);
    cx.help_look(tooltip.help_look());

    let room = Room::new(cx.window_size(), s.config.interface.rail_collapsed);
    let mut layer = Vec::new();
    let page = match s.page {
        Page::Instances => instances::view(s, cx, room, &mut layer),
        Page::Profiles => profiles::view(s, cx, room, &mut layer),
        Page::Queue => queue::view(s, cx, room, &mut layer),
        Page::Diagnostics => diagnostics::view(s, cx, room, &mut layer),
        Page::Settings => settings::view(s, cx, room, &mut layer),
    };
    let page = page.role("main").label(s.page.label());
    let window = col()
        .w_full()
        .h_full()
        .fill(t.c.bg_canvas)
        .motion(SPRING_LAYOUT)
        .child(top_bar::view(s, room))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(rail::view(s, room))
                .child(drawer::wrap(s, cx, room, page)),
        );

    if let Some(modal) = &s.modal {
        // Menus opened from a dialog belong above it.
        let mut menus = Vec::new();
        layer.push(modal::scrim((room.width, room.height)));
        layer.push(dialog(s, modal, room, &mut menus));
        layer.extend(menus);
    }
    layer.push(toasts::view(s, room));
    let root = rune_kit::root(window, layer);
    // Rune still fades colors under Reduce Motion. Here everything lands at once.
    if still { root.instant_changes() } else { root }
}

fn dialog(s: &Ui, modal: &Modal, room: Room, menus: &mut Vec<El>) -> El {
    match modal {
        Modal::Launch(form) => launch::view(s, form, room, menus),
        Modal::EditProfile(form) => profile_editor::view(s, form, room, menus),
        Modal::DeleteProfile(id) => confirm::delete_profile(s, *id, room),
        Modal::Inspect(open) => inspector::view(s, open, room),
        Modal::Error(error) => error_inspector::view(s, error, room),
        Modal::KillAll => confirm::kill_all(s, room),
        Modal::ResetSettings => confirm::reset_settings(s, room),
        Modal::Quit => confirm::quit(s, room),
        Modal::ReleaseLock => confirm::release_lock(s, room),
    }
}

/// Runs after the focused control had its chance at the key. Text fields leave the shortcuts to it.
pub fn on_key(s: &mut Ui, event: &KeyEvent, tx: &mut Tx) -> bool {
    // AltGr arrives as Ctrl and Alt together.
    if event.mods.alt || tx.key_repeat() {
        return false;
    }
    match event.key {
        Key::Escape => s.escape(),
        // The page behind a dialog can't be used.
        _ if s.modal.is_some() => false,
        Key::Command('f') => {
            find(s, tx);
            true
        }
        Key::Command('`') => {
            s.toggle_drawer();
            true
        }
        Key::Function(5) => {
            if !s.refreshing {
                s.refresh(tx);
            }
            true
        }
        _ => false,
    }
}

/// Goes to the page's search field, or to the client table's when the page has none. A drawer at
/// full height covers the page.
fn find(s: &mut Ui, tx: &mut Tx) {
    let field = if s.page == Page::Diagnostics || s.drawer == Drawer::Full {
        LOG_SEARCH
    } else {
        s.show(Page::Instances);
        CLIENT_SEARCH
    };
    tx.focus_when_shown(field, false);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::backend::UiCommand;
    use crate::scenes;
    use crate::worker::{WorkerEnd, channel};
    use rune::{ElementInfo, Env, Mods, Runtime};

    pub const WIDE: (f32, f32) = SIZE;

    /// A headless window showing a scene, and the worker's end of its channel.
    pub fn open(size: (f32, f32), setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        open_as(view, size, setup)
    }

    /// The same with something added to the window.
    fn open_as(
        view: fn(&Ui, &mut Cx<Ui>) -> El,
        size: (f32, f32),
        setup: impl FnOnce(&mut Ui),
    ) -> (Runtime<Ui>, WorkerEnd) {
        let (link, end) = channel();
        let mut state = Ui::new(link, crate::config::Config::default());
        setup(&mut state);
        let spec = AppSpec { view, ..spec() };
        let mut rt = spec
            .with_state(state)
            .headless_runtime(size, Env::new(true, 1.0));
        settle(&mut rt);
        (rt, end)
    }

    /// Lets a second pass. Springs are exact at any step, so few and long frames do.
    pub fn settle(rt: &mut Runtime<Ui>) {
        for _ in 0..10 {
            rt.frame(0.1);
        }
    }

    pub fn click(rt: &mut Runtime<Ui>, key: &str) {
        rt.click(key);
        settle(rt);
    }

    pub fn press(rt: &mut Runtime<Ui>, key: Key) {
        let command = matches!(key, Key::Command(_));
        rt.key(KeyEvent {
            key,
            mods: Mods {
                cmd: command,
                ctrl: command,
                ..Mods::default()
            },
        });
        settle(rt);
    }

    pub fn shows(rt: &Runtime<Ui>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    pub fn sent(end: &WorkerEnd) -> Vec<UiCommand> {
        end.commands.try_iter().collect()
    }

    /// Left, top, width and height of the element with this key.
    pub fn rect(rt: &Runtime<Ui>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("nothing is keyed {key}"))
            .rect
    }

    /// The key of the control that has the keyboard.
    pub fn focused(rt: &Runtime<Ui>) -> String {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
            .unwrap_or_default()
    }

    fn ancestors(all: &[ElementInfo], at: usize) -> impl Iterator<Item = &ElementInfo> {
        std::iter::successors(all[at].parent, |&up| all[up].parent).map(|up| &all[up])
    }

    /// Something sticks out of the window or of what holds it, or is cut off where no scrolling
    /// can reach it.
    pub fn misfits(rt: &Runtime<Ui>, (width, height): (f32, f32)) -> Vec<String> {
        let all = &rt.elements();
        let escaping = rt.overflow_warnings().into_iter();
        // An icon button may reach out by its padding, so that its icon lines up with text.
        let mut found: Vec<String> = escaping
            .filter(|warning| warning.overflow_pt > 8.0)
            .map(|warning| warning.message)
            .collect();
        for (at, e) in all.iter().enumerate() {
            let ([_, _, w, h], [x, y, seen_w, seen_h]) = (e.rect, e.visible);
            if e.exiting || seen_w <= 0.0 || seen_h <= 0.0 {
                continue;
            }
            if x.min(y) < -0.5 || x + seen_w > width + 0.5 || y + seen_h > height + 0.5 {
                found.push(format!("{} leaves the window: {:?}", e.path, e.rect));
            }
            let cut = [w - seen_w > 0.5, h - seen_h > 0.5];
            let reachable = |axis: usize| ancestors(all, at).any(|up| up.scroll_axes[axis]);
            if (e.text.is_some() || e.focusable) && (0..2).any(|axis| cut[axis] && !reachable(axis))
            {
                found.push(format!(
                    "{} is cut off: {:?} of {:?}",
                    e.path, e.visible, e.rect
                ));
            }
        }
        found
    }

    /// Children of one parent that lie over each other.
    pub fn overlaps(all: &[ElementInfo], parent: &str) -> Vec<String> {
        let row: Vec<&ElementInfo> = all
            .iter()
            .filter(|e| !e.exiting)
            .filter(|e| {
                e.parent
                    .is_some_and(|up| all[up].key.as_deref() == Some(parent))
            })
            .collect();
        row.windows(2)
            .filter(|pair| pair[0].rect[0] + pair[0].rect[2] > pair[1].rect[0] + 0.5)
            .map(|pair| format!("{} lies over {}", pair[0].path, pair[1].path))
            .collect()
    }

    #[test]
    fn every_scene_fits_its_window_and_is_accessible() {
        for (size, folded) in [
            (MIN_SIZE, false),
            ((1000.0, 640.0), false),
            (WIDE, false),
            (WIDE, true),
            ((1600.0, 900.0), false),
        ] {
            for (name, fill) in scenes::SCENES {
                let (rt, _end) = open(size, |s| {
                    fill(s);
                    s.config.interface.rail_collapsed = folded;
                });
                let all = rt.elements();
                let mut wrong = misfits(&rt, size);
                for part in ["top-bar", "top-status", "top-actions"] {
                    wrong.extend(overlaps(&all, part));
                }
                assert!(wrong.is_empty(), "{name} at {size:?}: {wrong:#?}");
                let issues = rt.a11y_audit();
                assert!(issues.is_empty(), "{name} at {size:?}: {issues:#?}");
            }
        }
    }

    #[test]
    fn a_name_without_spaces_breaks_instead_of_leaving_its_place() {
        use crate::backend::Notice;
        use crate::error::{BackendError, ErrorInfo};
        use crate::logging::{LogLine, Severity};
        use crate::state::Modal;

        let mut error = BackendError::NoWindow { seconds: 60 }.info(None);
        error.summary = format!("{}: {}", "MyAccount0".repeat(6), error.summary);
        type Place = fn(&mut Ui, ErrorInfo);
        let places: [(&str, Place); 4] = [
            ("message", |s, error| {
                s.toasts.push(Notice::Error(error), 0.0)
            }),
            ("dialog", |s, error| s.modal = Some(Modal::Error(error))),
            ("page", |s, error| {
                s.page = Page::Diagnostics;
                s.audit.as_mut().expect("a scan").last_error = Some(error);
            }),
            ("drawer", |s, _| s.drawer = Drawer::Open),
        ];
        for size in [MIN_SIZE, WIDE] {
            for (place, fill) in places {
                let (rt, _end) = open(size, |s| {
                    let mut all = scenes::SCENES.iter();
                    let scene = all.find(|(name, _)| *name == "diagnostics_error_drawer");
                    scene.expect("the scene exists").1(s);
                    s.page = Page::Instances;
                    s.drawer = Drawer::Closed;
                    let line = LogLine {
                        seq: 9_000,
                        at: chrono::Local::now(),
                        severity: Severity::Error,
                        instance: None,
                        text: error.summary.as_str().into(),
                    };
                    s.apply(crate::backend::UiEvent::Log(vec![line]), 0.0);
                    fill(s, error.clone());
                });
                let wrong = misfits(&rt, size);
                assert!(wrong.is_empty(), "{place} at {size:?}: {wrong:#?}");
            }
        }
    }

    #[test]
    fn a_page_taller_than_the_window_is_noticed() {
        fn tall(s: &Ui, cx: &mut Cx<Ui>) -> El {
            let line = rune::text("Below the window").absolute(300.0, 900.0);
            col().w_full().h_full().child(view(s, cx)).child(line)
        }
        let (rt, _end) = open_as(tall, WIDE, |_| ());
        assert!(!misfits(&rt, WIDE).is_empty());
    }

    #[test]
    fn tab_goes_through_the_bar_and_then_the_rail() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        let order = std::array::from_fn::<_, 10, _>(|_| {
            press(&mut rt, Key::Tab);
            focused(&rt)
        });
        assert_eq!(
            order,
            [
                "top-lock",
                "top-watcher",
                "top-launch-selected",
                "top-launch",
                "top-kill-all",
                "top-refresh",
                "top-config-folder",
                "rail-instances",
                "rail-repository",
                "rail-fold",
            ]
        );
    }

    /// Rune draws on every refresh of the screen for a loop that has no rate of its own.
    #[test]
    fn at_rest_nothing_draws_on_every_refresh() {
        let is_busy = |fill: fn(&mut Ui)| {
            let (mut rt, _end) = open(WIDE, fill);
            // A lock that has just changed glows a little longer.
            settle(&mut rt);
            rt.frame(0.1)
        };
        let all = scenes::SCENES.iter();
        let busy: Vec<_> = all
            .filter(|(_, fill)| is_busy(*fill))
            .map(|(name, _)| name)
            .collect();
        assert!(busy.is_empty(), "{busy:?}");
    }

    #[test]
    fn reduced_motion_lands_everything_at_once() {
        for still in [false, true] {
            let (mut rt, _end) = open(WIDE, |s| s.config.interface.reduce_motion = still);
            let breathes = rt.next_wake().is_some();
            assert_eq!(breathes, !still, "the watcher's switch");
            rt.click("rail-settings");
            rt.click("rail-fold");
            rt.frame(1.0 / 60.0);
            let early = ["rail", "rail-indicator"].map(|key| rect(&rt, key));
            settle(&mut rt);
            let late = ["rail", "rail-indicator"].map(|key| rect(&rt, key));
            assert_eq!(early == late, still);
        }
    }

    #[test]
    fn shortcuts_do_what_the_settings_page_says() {
        let (mut rt, end) = open(WIDE, scenes::instances_populated);
        press(&mut rt, Key::Function(5));
        assert_eq!(sent(&end), [UiCommand::Refresh]);
        press(&mut rt, Key::Command('`'));
        rt.update(|s, _| assert_eq!(s.drawer, crate::state::Drawer::Open));
        press(&mut rt, Key::Escape);
        rt.update(|s, _| assert_eq!(s.drawer, crate::state::Drawer::Closed));
        rt.update(|s, _| s.show(Page::Settings));
        settle(&mut rt);
        press(&mut rt, Key::Command('f'));
        rt.update(|s, _| assert_eq!(s.page, Page::Instances));
    }

    #[test]
    fn shortcuts_work_while_typing() {
        fn with_field(s: &Ui, cx: &mut Cx<Ui>) -> El {
            let field = crate::components::form::search(
                "field",
                "Find",
                &s.rows.search,
                |s| &mut s.rows.search,
                |_, _| (),
            );
            col()
                .w_full()
                .h_full()
                .child(field)
                .child(view(s, cx).grow(1.0).min_h(0.0))
        }
        let (mut rt, end) = open_as(with_field, WIDE, |s| s.page = Page::Settings);
        click(&mut rt, "field");
        press(&mut rt, Key::Text("a".into()));
        press(&mut rt, Key::Function(5));
        assert_eq!(sent(&end), [UiCommand::Refresh]);
        press(&mut rt, Key::Command('`'));
        rt.update(|s, _| {
            assert_eq!(s.rows.search.text, "a");
            assert_eq!(s.drawer, crate::state::Drawer::Open);
        });
        // One closes the drawer and one leaves the field, whichever the field lets go first.
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
        assert_eq!(focused(&rt), "");
        rt.update(|s, _| assert_eq!(s.drawer, crate::state::Drawer::Closed));
        click(&mut rt, "field");
        press(&mut rt, Key::Command('f'));
        rt.update(|s, _| assert_eq!(s.page, Page::Instances));
    }

    #[test]
    fn a_dialog_keeps_shortcuts_from_the_page_behind_it() {
        let (mut rt, end) = open(WIDE, scenes::confirm_kill_all);
        press(&mut rt, Key::Function(5));
        assert_eq!(sent(&end), []);
        press(&mut rt, Key::Escape);
        assert!(!shows(&rt, "confirm-kill-all"));
    }
}
