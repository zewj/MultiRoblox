//! The message stack in the bottom right corner.

use super::Room;
use crate::backend::Notice;
use crate::components::{Button, icons};
use crate::error::ErrorInfo;
use crate::motion::{self, SPRING_LAYOUT};
use crate::state::{Drawer, Modal, Ui, recovery_label};
use crate::theme::{Tone, theme};
use crate::toasts::{Reader, Toast, ToastId};
use rune::{El, Icon, Shadow, col, icon, row, text};

const WIDTH: f32 = 360.0;
/// The drawer along the bottom edge: its header, and what it adds when it is open.
const DRAWER_HEADER: f32 = 36.0;
const DRAWER_OPEN: f32 = 240.0;
/// Under this height an open drawer leaves too little room above it for a full stack.
const ROOM_ABOVE_DRAWER: f32 = 760.0;
const TOP_BAR: f32 = 52.0;
/// An error whose headline takes two lines, and what its cause adds.
const MESSAGE: f32 = 105.0;
const CAUSE: f32 = 66.0;

struct Look {
    role: &'static str,
    kind: &'static str,
    picture: &'static Icon,
    tone: Tone,
}

impl From<&Notice> for Look {
    fn from(notice: &Notice) -> Self {
        let (role, kind, picture, tone) = match notice {
            Notice::Done(_) => ("status", "Done", &icons::CHECK, Tone::Running),
            Notice::Warning(_) => ("status", "Warning", &icons::WARNING, Tone::Launching),
            Notice::Error(_) => ("alert", "Error", &icons::ERROR, Tone::Failed),
        };
        Self {
            role,
            kind,
            picture,
            tone,
        }
    }
}

fn frame(toast: &Toast, content: El) -> El {
    let t = theme();
    let id = toast.id;
    let look = Look::from(&toast.notice);
    row()
        .key(format!("toast-{id}"))
        .role(look.role)
        .w_full()
        .py(t.space.sm)
        .pl(t.space.md)
        .pr(t.space.sm)
        .gap(t.space.sm)
        .items_start()
        .radius(t.radius.card)
        .fill(t.c.bg_elevated)
        .border(1.0, t.c.border_control)
        .box_shadow(Shadow {
            y: 8.0,
            blur: 24.0,
            color: rune::Color::BLACK.alpha(0.45),
            ..Shadow::default()
        })
        .motion(SPRING_LAYOUT)
        .transition(motion::toast())
        // Takes the clicks that would otherwise reach the page below it.
        .on_drag(|_: &mut Ui, _, _| {})
        .on_hover_change(move |s: &mut Ui, inside, _| {
            s.toasts.read_by(Reader::Pointer, id, inside);
        })
        // Without a ring it only got here because a click dismissed the message next to it.
        .on_focus_within_change(move |s: &mut Ui, inside, tx| {
            s.toasts
                .read_by(Reader::Keyboard, id, inside && tx.focus_visible());
        })
        .child(
            icon(look.picture, 16.0)
                .color(look.tone.hue())
                .role("img")
                .label(look.kind)
                .mt(6.0),
        )
        .child(content.grow(1.0).shrink().min_w(0.0))
        .child(
            Button::new("Dismiss")
                .key(format!("toast-{id}-dismiss"))
                .icon(&icons::CLOSE)
                .icon_only(true)
                .quiet()
                .small()
                .on_press(move |s, _| s.toasts.dismiss(id)),
        )
}

fn headline(words: &str) -> El {
    let t = theme();
    text(words)
        .font(t.ty.label)
        .color(t.c.text_primary)
        .wrap_anywhere()
        .pt(5.0)
}

/// Only what happened. A button here would throw away the dialog above it.
fn brief(toast: &Toast) -> El {
    let words = match &toast.notice {
        Notice::Done(words) | Notice::Warning(words) => words,
        Notice::Error(error) => &error.summary,
    };
    frame(toast, headline(words).max_lines(2))
}

fn full(toast: &Toast, causes: bool) -> El {
    match &toast.notice {
        Notice::Done(words) | Notice::Warning(words) => frame(toast, headline(words)),
        Notice::Error(error) => frame(toast, failure(toast.id, error, causes)),
    }
}

fn failure(id: ToastId, error: &ErrorInfo, causes: bool) -> El {
    let t = theme();
    let details = error.clone();
    let recover = error.recovery.map(|recovery| {
        Button::new(recovery_label(recovery))
            .key(format!("toast-{id}-recover"))
            .small()
            .on_press(move |s, tx| s.recover(recovery, tx))
    });
    col()
        .pb(t.space.xs)
        .child(headline(&error.summary))
        .children(causes.then(|| {
            text(error.cause.as_str())
                .font(t.ty.small)
                .color(t.c.text_secondary)
                .wrap()
                .max_lines(4)
                .pt(2.0)
        }))
        .child(
            row()
                .pt(t.space.sm)
                .gap(t.space.xs)
                .children(recover)
                .child(
                    Button::new("Details")
                        .key(format!("toast-{id}-details"))
                        .small()
                        .quiet()
                        .on_press(move |s, _| s.modal = Some(Modal::Error(details.clone()))),
                ),
        )
}

fn drawer_height(drawer: Drawer, room: Room) -> f32 {
    match drawer {
        Drawer::Open if room.height >= ROOM_ABOVE_DRAWER => DRAWER_HEADER + DRAWER_OPEN,
        Drawer::Closed | Drawer::Open | Drawer::Full => DRAWER_HEADER,
    }
}

pub fn view(s: &Ui, room: Room) -> El {
    let t = theme();
    let list = s.toasts.list();
    // As tall as the window, so a new message doesn't have to push the others up first.
    let stack = col()
        .key("toasts")
        .w(WIDTH.min(room.width - 2.0 * t.space.lg))
        .gap(t.space.sm)
        .justify_end();
    let (bottom, shown): (f32, Vec<El>) = match &s.modal {
        // One message fits into the strip under a dialog.
        Some(modal) => {
            let news = list.iter().rev().find(|toast| {
                !matches!((modal, &toast.notice), (Modal::Error(open), Notice::Error(error)) if open == error)
            });
            (t.space.sm, news.map(brief).into_iter().collect())
        }
        None => {
            let bottom = drawer_height(s.drawer, room) + t.space.lg;
            let spare = room.height - TOP_BAR - bottom - MESSAGE * list.len() as f32;
            // The newest errors get theirs first. "Details" has them all.
            let most = (spare / CAUSE).max(0.0) as usize;
            let explained: Vec<ToastId> = list
                .iter()
                .rev()
                .filter(|toast| matches!(toast.notice, Notice::Error(_)))
                .take(most)
                .map(|toast| toast.id)
                .collect();
            let shown = list
                .iter()
                .map(|toast| full(toast, explained.contains(&toast.id)));
            (bottom, shown.collect())
        }
    };
    let stack = if shown.is_empty() {
        stack
    } else {
        stack.role("region").label("Messages")
    };
    stack
        .pin(None, Some(0.0), Some(t.space.lg), Some(bottom))
        .modal_exempt(true)
        .children(shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::app::{MIN_SIZE, spec};
    use crate::backend::{UiCommand, UiEvent};
    use crate::config::Config;
    use crate::error::{BackendError, Recovery};
    use crate::instance::InstanceId;
    use crate::scenes::{SCENES, instances_populated};
    use crate::state::Page;
    use crate::worker::{WorkerEnd, channel};
    use rune::{AppSpec, Cx, Env, Key, Runtime, el};

    fn done(words: &str) -> Notice {
        Notice::Done(words.into())
    }

    fn failed(id: InstanceId) -> Notice {
        let error = BackendError::NoWindow { seconds: 60 };
        Notice::Error(error.info(Some(Recovery::Relaunch(id))))
    }

    /// The worker has something to say.
    fn tell(end: &WorkerEnd, notice: Notice) {
        end.events.send(UiEvent::Notice(notice)).unwrap();
    }

    /// Left edge, top edge and opacity of a toast on each frame until it rests or is gone.
    fn path(rt: &mut Runtime<Ui>, key: &str) -> Vec<[f32; 3]> {
        let mut path = Vec::new();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let toast = elements.iter().find(|e| e.key.as_deref() == Some(key));
            let Some(toast) = toast else { break };
            path.push([toast.rect[0], toast.rect[1], toast.opacity]);
        }
        path.dedup();
        path
    }

    #[test]
    fn good_news_leaves_after_four_seconds() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, done("Saved"));
        for _ in 0..3 {
            settle(&mut rt);
            assert!(shows(&rt, "toast-1"));
        }
        settle(&mut rt);
        settle(&mut rt);
        assert!(!shows(&rt, "toast-1"));
    }

    #[test]
    fn a_message_waits_for_whoever_reads_it() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, done("Saved"));
        settle(&mut rt);
        let [x, y, ..] = rect(&rt, "toast-1");
        rt.pointer_move(x + 60.0, y + 8.0);
        for _ in 0..10 {
            settle(&mut rt);
        }
        assert!(shows(&rt, "toast-1"));
        rt.pointer_move(20.0, 20.0);
        settle(&mut rt);
        assert!(shows(&rt, "toast-1"), "it has three seconds left");
        for _ in 0..3 {
            settle(&mut rt);
        }
        assert!(!shows(&rt, "toast-1"));
    }

    #[test]
    fn nothing_moves_away_under_the_pointer() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, failed(1));
        tell(&end, done("Saved"));
        settle(&mut rt);
        let button = rect(&rt, "toast-1-details");
        rt.pointer_move(button[0] + 4.0, button[1] + 4.0);
        for _ in 0..10 {
            settle(&mut rt);
        }
        assert!(shows(&rt, "toast-2"));
        assert_eq!(rect(&rt, "toast-1-details"), button);
        rt.pointer_move(20.0, 20.0);
        for _ in 0..4 {
            settle(&mut rt);
        }
        assert!(!shows(&rt, "toast-2"));
    }

    #[test]
    fn the_clock_goes_on_once_the_message_being_read_is_gone() {
        for way in ["toast-1-dismiss", "toast-1-details"] {
            let (mut rt, end) = open(WIDE, |_| {});
            tell(&end, failed(1));
            tell(&end, done("Saved"));
            settle(&mut rt);
            let [x, y, ..] = rect(&rt, way);
            rt.pointer_move(x + 4.0, y + 4.0);
            settle(&mut rt);
            rt.pointer_down(x + 4.0, y + 4.0);
            rt.pointer_up(x + 4.0, y + 4.0);
            settle(&mut rt);
            assert!(!shows(&rt, "toast-1") && shows(&rt, "toast-2"), "{way}");
            for _ in 0..5 {
                settle(&mut rt);
            }
            assert!(!shows(&rt, "toast-2"), "{way}");
        }
    }

    #[test]
    fn the_keyboard_holds_them_as_the_pointer_does() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, failed(1));
        tell(&end, done("Saved"));
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("toast-1-details", true));
        for _ in 0..10 {
            settle(&mut rt);
        }
        assert!(shows(&rt, "toast-2"));
        press(&mut rt, Key::Enter);
        assert!(shows(&rt, "error-inspector") && shows(&rt, "toast-2"));
        for _ in 0..5 {
            settle(&mut rt);
        }
        assert!(!shows(&rt, "toast-2"));
    }

    #[test]
    fn it_comes_in_from_the_right_and_leaves_that_way() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, failed(1));
        let coming = path(&mut rt, "toast-1");
        rt.click("toast-1-dismiss");
        let mut going = path(&mut rt, "toast-1");
        assert!(!shows(&rt, "toast-1"));

        let (first, last) = (coming[0], coming[coming.len() - 1]);
        assert!(first[0] > last[0] + 24.0 && first[1] > last[1] + 4.0 && first[2] < 0.1);
        assert_eq!(last[2], 1.0);
        let arrives = |[a, b]: &[[f32; 3]; 2]| a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2];
        assert!(coming.array_windows().all(arrives), "{coming:?}");
        going.reverse();
        assert!(going.array_windows().all(arrives), "{going:?}");
    }

    #[test]
    fn older_ones_make_room_and_close_ranks() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, failed(1));
        settle(&mut rt);
        let alone = rect(&rt, "toast-1")[1];
        tell(&end, failed(2));
        let up = path(&mut rt, "toast-1");
        rt.click("toast-2-dismiss");
        let down = path(&mut rt, "toast-1");
        assert!(up.len() > 5 && up.array_windows().all(|[a, b]| a[1] >= b[1]));
        assert!(down.len() > 5 && down.array_windows().all(|[a, b]| a[1] <= b[1]));
        assert_eq!(down[down.len() - 1][1], alone);
    }

    #[test]
    fn under_reduce_motion_it_is_just_there() {
        let (mut rt, end) = open(WIDE, |s| s.config.interface.reduce_motion = true);
        tell(&end, failed(1));
        assert_eq!(path(&mut rt, "toast-1").len(), 1);
        rt.click("toast-1-dismiss");
        assert_eq!(path(&mut rt, "toast-1"), [[0.0; 3]; 0]);
    }

    #[test]
    fn an_error_is_settled_from_its_message() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let stuck = BackendError::StillRunning.info(Some(Recovery::Stop(1)));
        for notice in [failed(5), failed(6), Notice::Error(stuck)] {
            tell(&end, notice);
        }
        settle(&mut rt);
        click(&mut rt, "toast-1-recover");
        assert_eq!(sent(&end), [UiCommand::Restart(vec![5])]);
        assert!(!shows(&rt, "toast-1"));
        click(&mut rt, "toast-2-dismiss");
        assert!(!shows(&rt, "toast-2"));
        for _ in 0..20 {
            settle(&mut rt);
        }
        assert!(shows(&rt, "toast-3"), "errors stay");
        click(&mut rt, "toast-3-details");
        assert!(shows(&rt, "error-inspector") && !shows(&rt, "toast-3"));
        press(&mut rt, Key::Escape);
        assert!(shows(&rt, "toast-3"));
        assert_eq!(rt.presented_focus_key(), Some("toast-3-details"));
    }

    #[test]
    fn it_takes_clicks_only_where_a_message_is() {
        /// A page that notices every click.
        fn page(s: &Ui, cx: &mut Cx<Ui>) -> El {
            let page = el()
                .size(WIDE.0, WIDE.1)
                .on_press(|s: &mut Ui| s.page = Page::Queue);
            rune_kit::root(page, vec![view(s, Room::new(cx.window_size(), false))])
        }
        let (link, end) = channel();
        let mut rt = AppSpec {
            view: page,
            ..spec()
        }
        .with_state(Ui::new(link, Config::default()))
        .headless_runtime(WIDE, Env::new(true, 1.0));
        tell(&end, failed(1));
        tell(&end, failed(2));
        settle(&mut rt);
        let [x, y, w, _] = rect(&rt, "toast-2");
        let mut reaches_the_page = |x, y| {
            rt.update(|s, _| s.page = Page::Instances);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(&mut rt);
            rt.state.page == Page::Queue
        };
        assert!(!reaches_the_page(x + w / 2.0, y + 8.0), "on a message");
        assert!(reaches_the_page(x + w / 2.0, y - 4.0), "between two");
        assert!(reaches_the_page(x + w / 2.0, 40.0), "above them all");
        assert!(reaches_the_page(x - 4.0, y + 8.0), "beside them");
    }

    #[test]
    fn a_dialog_behind_it_stays_open_and_closable() {
        let (mut rt, end) = open(WIDE, |s| s.modal = Some(Modal::KillAll));
        tell(&end, failed(1));
        tell(&end, done("Saved"));
        settle(&mut rt);
        assert!(!shows(&rt, "toast-1"), "only the news fits below a dialog");
        click(&mut rt, "toast-2-dismiss");
        assert!(rt.state.modal.is_some());
        let [x, ..] = rect(&rt, "toast-1");
        rt.pointer_down(x + 100.0, 100.0);
        rt.pointer_up(x + 100.0, 100.0);
        settle(&mut rt);
        assert!(rt.state.modal.is_none());
    }

    #[test]
    fn it_never_covers_a_dialog() {
        for (name, scene) in SCENES {
            let (mut rt, end) = open(MIN_SIZE, scene);
            if rt.state.modal.is_none() {
                continue;
            }
            tell(&end, failed(1));
            settle(&mut rt);
            let newest = rt.state.toasts.list().last().map(|toast| toast.id);
            let message = format!("toast-{}", newest.unwrap());
            let [_, y, _, h] = rect(&rt, "dialog-panel");
            assert!(rect(&rt, &message)[1] >= y + h, "{name}");
        }
    }

    #[test]
    fn four_long_errors_fit_the_smallest_window() {
        let (mut rt, end) = open(MIN_SIZE, |_| {});
        for id in 1..=5 {
            tell(&end, failed(id));
        }
        settle(&mut rt);
        assert!(!shows(&rt, "toast-1"), "four at most");
        assert!(rect(&rt, "toast-2")[1] >= 0.0);
        let [_, y, _, h] = rect(&rt, "toast-5");
        assert_eq!(y + h, MIN_SIZE.1 - DRAWER_HEADER - theme().space.lg);
    }

    #[test]
    fn four_failed_clients_leave_the_top_bar_free() {
        for size in [MIN_SIZE, WIDE, (1366.0, 768.0), (1920.0, 1080.0)] {
            for drawer in [Drawer::Closed, Drawer::Open] {
                let (mut rt, end) = open(size, |s| s.drawer = drawer);
                for id in 1..=4 {
                    let mut error = BackendError::NoWindow { seconds: 60 }.info(None);
                    error.summary = format!("Farm {id}: {}", error.summary);
                    tell(&end, Notice::Error(error));
                }
                settle(&mut rt);
                let [_, bar, _, h] = rect(&rt, "top-bar");
                let top = rect(&rt, "toast-1")[1];
                assert!(top >= bar + h, "{top} at {size:?}, {drawer:?}");
            }
        }
    }

    #[test]
    fn a_screen_reader_is_told_how_serious_it_is() {
        let (mut rt, end) = open(WIDE, |_| {});
        tell(&end, done("Saved"));
        tell(&end, Notice::Warning("Nothing to tile".into()));
        tell(&end, failed(1));
        settle(&mut rt);
        let elements = rt.elements();
        let role = |key: &str| {
            let toast = elements.iter().find(|e| e.key.as_deref() == Some(key));
            toast.map(|e| e.role)
        };
        let roles = ["toast-1", "toast-2", "toast-3"].map(role);
        assert_eq!(roles, [Some("status"), Some("status"), Some("alert")]);
        for kind in ["Done", "Warning", "Error"] {
            assert!(elements.iter().any(|e| e.label.as_deref() == Some(kind)));
        }
    }
}
