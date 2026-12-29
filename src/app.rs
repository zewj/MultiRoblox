//! The window: bar, rail, page, drawer and dialogs around the current state, and the shortcuts.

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
    let tooltip = TooltipStyle::from_kit(&t.kit, TooltipAppearance::Large);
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
        layer.push(dialog(s, modal, room, &mut menus));
        layer.extend(menus);
    }
    layer.push(toasts::view(s, room));
    let root = rune_kit::root(window, layer);
    // Rune still fades colours under Reduce Motion. Here everything lands at once.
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
    }
}

/// Runs after the focused control had its chance at the key.
pub fn on_key(s: &mut Ui, event: &KeyEvent, tx: &mut Tx) -> bool {
    // AltGr arrives as Ctrl and Alt together.
    if event.mods.alt {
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
            s.refresh(tx);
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
    use rune::{Env, Mods, Runtime};

    pub const WIDE: (f32, f32) = SIZE;

    /// A headless window showing a scene, and the worker's end of its channel.
    pub fn open(size: (f32, f32), setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        let (link, end) = channel();
        let mut state = Ui::new(link, crate::config::Config::default());
        setup(&mut state);
        let mut rt = spec()
            .with_state(state)
            .headless_runtime(size, Env::new(true, 1.0));
        settle(&mut rt);
        (rt, end)
    }

    pub fn settle(rt: &mut Runtime<Ui>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    pub fn click(rt: &mut Runtime<Ui>, key: &str) {
        rt.click(key);
        settle(rt);
    }

    pub fn press(rt: &mut Runtime<Ui>, key: Key) {
        let command = matches!(key, Key::Command(_));
        let mac = cfg!(target_os = "macos");
        rt.key(KeyEvent {
            key,
            mods: Mods {
                cmd: command,
                ctrl: command && !mac,
                logo: command && mac,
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

    #[test]
    fn every_scene_fits_its_window_and_is_accessible() {
        for size in [MIN_SIZE, (1000.0, 640.0), WIDE] {
            for (name, fill) in scenes::SCENES {
                let (rt, _end) = open(size, fill);
                for e in rt.elements() {
                    let [_, _, seen, _] = e.visible;
                    if seen <= 0.0 || e.exiting {
                        continue;
                    }
                    let [x, _, w, _] = e.rect;
                    assert!(
                        x >= -0.5 && x + w <= size.0 + 0.5,
                        "{name} at {size:?}: {} spans {x} to {}",
                        e.path,
                        x + w
                    );
                }
                let issues = rt.a11y_audit();
                assert!(issues.is_empty(), "{name} at {size:?}: {issues:#?}");
            }
        }
    }

    #[test]
    fn shortcuts_do_what_the_settings_page_says() {
        let (mut rt, end) = open(WIDE, scenes::instances_populated);
        press(&mut rt, Key::Function(5));
        assert_eq!(sent(&end), [UiCommand::Refresh]);
        rt.update(|s, _| s.show(Page::Settings));
        settle(&mut rt);
        press(&mut rt, Key::Command('f'));
        rt.update(|s, _| assert_eq!(s.page, Page::Instances));
        press(&mut rt, Key::Command('`'));
        rt.update(|s, _| assert_eq!(s.drawer, crate::state::Drawer::Open));
        press(&mut rt, Key::Escape);
        rt.update(|s, _| assert_eq!(s.drawer, crate::state::Drawer::Closed));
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
