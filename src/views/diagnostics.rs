//! Lock and process audit, the full log, and the diagnostics export.

use super::{Room, lock_words};
use crate::backend::{Audit, LockStatus, PlayerStatus};
use crate::components::{Button, badge, icons, log_list, panel};
use crate::error::{ErrorInfo, Recovery};
use crate::logging::Severity;
use crate::state::{Drawer, Ui, recovery_label};
use crate::theme::theme;
use crate::util::{self, fmt_duration};
use rune::{Cx, El, Transition, col, icon, row, text};
use std::path::Path;

/// From this width the audit fits beside the log.
const BESIDE_FROM: f32 = 940.0;
const AUDIT_WIDTH: f32 = 312.0;
/// The page scrolls before the log gets shorter than this.
const LOG_MIN: f32 = 300.0;

pub fn view(s: &Ui, _cx: &mut Cx<Ui>, room: Room, _layer: &mut Vec<El>) -> El {
    let t = theme();
    let wide = room.content() >= BESIDE_FROM;
    let header = panel::page_header(
        "Diagnostics & logs",
        "Exports leave out names, links, arguments, tags and notes. Server codes and your user name are masked.",
        vec![
            Button::new("Scan now")
                .key("scan")
                .icon(&icons::REFRESH)
                .busy(s.refreshing)
                .help("Look for Roblox clients again")
                .keys(&["F5"])
                .on_press(|s, tx| s.refresh(tx)),
            Button::new("Export diagnostics")
                .key("export")
                .icon(&icons::EXPORT)
                .primary()
                .on_press(|s, tx| s.export(tx)),
        ],
    );
    // An open drawer already shows the log, so the page leaves its own out.
    let body = match (s.drawer, wide) {
        (Drawer::Open | Drawer::Full, true) => audit(s, Shape::Thirds),
        (Drawer::Open | Drawer::Full, false) => audit(s, Shape::Halves),
        (Drawer::Closed, true) => row()
            .w_full()
            .h(LOG_MIN)
            .grow(1.0)
            .gap(t.space.lg)
            .child(log(s).grow(1.0).shrink().min_w(0.0))
            .child(audit(s, Shape::Stack).w(AUDIT_WIDTH)),
        (Drawer::Closed, false) => col()
            .w_full()
            .grow(1.0)
            .gap(t.space.lg)
            .child(log(s).h(LOG_MIN).grow(1.0))
            .child(audit(s, Shape::Halves)),
    };
    panel::scrolling(
        "diagnostics-page",
        col()
            .w_full()
            .min_h_frac(1.0)
            .padding(t.space.lg)
            .gap(t.space.lg)
            .child(header)
            .children(problems(s))
            // A fade would show both forms of the page through each other.
            .child(body.transition(Transition::none())),
    )
}

fn log(s: &Ui) -> El {
    let t = theme();
    let (shown, all) = (s.log.shown_len(), s.log.len());
    let amount = if shown == all {
        util::count(all, "line")
    } else {
        format!("{shown} of {}", util::count(all, "line"))
    };
    panel::surface()
        .key("log-card")
        .child(
            row()
                .w_full()
                .pl(t.space.lg)
                .pr(t.space.md)
                .pt(t.space.md)
                .gap(t.space.md)
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(t.space.sm)
                        .center_y()
                        .child(heading("Log"))
                        .child(text(amount).font(t.ty.small_number).color(t.c.text_muted)),
                )
                .child(log_list::actions(s, false)),
        )
        .child(
            row()
                .w_full()
                .px(t.space.lg)
                .py(t.space.md)
                .child(log_list::filters(s, true)),
        )
        .children(log_list::scope_note(s).map(|note| note.px(t.space.lg).pb(t.space.md)))
        .child(panel::divider())
        .child(log_list::list(s))
}

fn heading(words: &str) -> El {
    let t = theme();
    text(words)
        .role("heading")
        .font(t.ty.heading)
        .color(t.c.text_primary)
}

/// What is wrong with the lock, then the last error if that is something else.
fn problems(s: &Ui) -> Vec<El> {
    let t = theme();
    let lock = match &s.lock {
        LockStatus::Blocked(error) => Some((Severity::Warn, error)),
        LockStatus::Failed(error) => Some((Severity::Error, error)),
        LockStatus::Held { .. } | LockStatus::Released => None,
    };
    let last = s.audit.as_ref().and_then(|audit| audit.last_error.as_ref());
    let last = last
        .filter(|last| lock.is_none_or(|(_, error)| error != *last))
        .filter(|last| !last.recovery.is_some_and(|step| s.is_settled(step)));
    let lock = lock.map(|(severity, error)| {
        let tone = log_list::tone(severity);
        problem("lock-problem", severity, None, error)
            .role("alert")
            .fill(tone.pill())
            .border(1.0, tone.edge())
    });
    let last = last.map(|error| {
        problem("last-error", Severity::Error, Some("Last error"), error)
            .fill(t.c.bg_surface)
            .border(1.0, t.c.border_subtle)
    });
    lock.into_iter().chain(last).collect()
}

fn problem(key: &'static str, severity: Severity, kicker: Option<&str>, error: &ErrorInfo) -> El {
    let t = theme();
    let ink = log_list::tone(severity).text();
    let recovery = error
        .recovery
        // The log is already on this page.
        .filter(|recovery| *recovery != Recovery::OpenLogs)
        .map(|recovery| {
            Button::new(recovery_label(recovery))
                .key(format!("{key}-recover"))
                .on_press(move |s, tx| s.recover(recovery, tx))
        });
    row()
        .key(key)
        .w_full()
        .px(t.space.lg)
        .py(t.space.md)
        .gap(t.space.md)
        .items_start()
        .radius(t.radius.card)
        .child(
            icon(log_list::picture(severity), 18.0)
                .color(ink)
                .mt(1.0)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .children(kicker.map(|kicker| text(kicker).font(t.ty.small_label).color(ink)))
                .child(heading(&error.summary).wrap_anywhere())
                .child(
                    text(error.cause.as_str())
                        .font(t.ty.body)
                        .color(t.c.text_secondary)
                        .wrap(),
                )
                .child(panel::copyable(
                    &format!("{key}-code"),
                    "error code",
                    &error.code,
                )),
        )
        .children(recovery)
}

/// How the three parts of the audit share the space.
#[derive(Clone, Copy)]
enum Shape {
    Stack,
    Halves,
    Thirds,
}

fn audit(s: &Ui, shape: Shape) -> El {
    let t = theme();
    let part = |parts: Vec<El>| {
        let mut part = col().grow(1.0).w(0.0).gap(t.space.md);
        for (i, facts) in parts.into_iter().enumerate() {
            if i > 0 {
                part = part.child(panel::divider());
            }
            part = part.child(facts);
        }
        part
    };
    let (lock, processes, system) = (lock(s), processes(s), system(s));
    let parts = match shape {
        Shape::Stack => vec![part(vec![lock, processes, system])],
        Shape::Halves => vec![part(vec![lock, system]), part(vec![processes])],
        Shape::Thirds => vec![part(vec![lock]), part(vec![processes]), part(vec![system])],
    };
    let body = row()
        .w_full()
        .px(t.space.lg)
        .py(t.space.md)
        .gap(t.space.xl)
        .items_start()
        .children(parts);
    panel::surface().key("audit").child(match shape {
        // As high as the log beside it, so that the page never hides the newest line.
        Shape::Stack => panel::scrolling("audit-scroll", body),
        Shape::Halves | Shape::Thirds => body,
    })
}

fn group(title: &str, side: Option<El>, facts: Vec<El>) -> El {
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .h(30.0)
                .justify_between()
                .center_y()
                .child(heading(title))
                .children(side),
        )
        .children(facts)
}

/// A value that is too long to stand beside its label goes under it.
fn fact(label: &str, value: El) -> El {
    let t = theme();
    let part = || row().min_h(28.0).center_y();
    row()
        .w_full()
        .flex_wrap()
        .gaps(0.0, t.space.lg)
        .justify_between()
        .child(part().child(text(label).font(t.ty.body).color(t.c.text_secondary)))
        .child(part().shrink().min_w(0.0).child(value))
}

/// Ends its copy icon where the plain values around it end.
fn copyable(key: &str, what: &str, words: &str) -> El {
    panel::copyable(key, what, words).mr(-7.0)
}

fn lock(s: &Ui) -> El {
    let t = theme();
    let (tone, words) = lock_words(&s.lock);
    let meaning = |words| {
        text(words)
            .font(t.ty.small)
            .color(t.c.text_secondary)
            .wrap()
    };
    let switch = |button: Button, on: bool| {
        row()
            .pt(t.space.sm)
            .child(button.key("lock-switch").small().on_press(move |s, tx| {
                if on {
                    s.set_lock(true, tx)
                } else {
                    s.release_lock(tx)
                }
            }))
    };
    let take = || {
        let button = Button::new("Take the lock").icon(&icons::LOCK);
        switch(
            button.help("Every launch opens its own window again."),
            true,
        )
    };
    let facts = match &s.lock {
        LockStatus::Held { since } => {
            let scanned = s.audit.as_ref().map(|audit| audit.scanned_at);
            let held = scanned.and_then(|now| (now - *since).to_std().ok());
            let held = held.map_or(String::new(), |held| format!(" ({})", fmt_duration(held)));
            let release = Button::new("Release the lock").icon(&icons::UNLOCK);
            let client_open = s
                .audit
                .as_ref()
                .is_some_and(|audit| !(audit.launched.is_empty() && audit.adopted.is_empty()));
            let after = if client_open {
                "An open client takes it at once. You only get it back when every client is closed."
            } else {
                "Roblox goes back to one window until you take the lock again or launch from here."
            };
            vec![
                fact(
                    "Held since",
                    panel::value(format!("{}{held}", since.format("%H:%M"))),
                ),
                meaning("Every launch opens its own window while MultiRoblox holds the lock."),
                switch(release.help(after), false),
            ]
        }
        LockStatus::Released => vec![
            meaning("MultiRoblox doesn't hold the lock, so Roblox keeps to one window."),
            take(),
        ],
        LockStatus::Blocked(error) | LockStatus::Failed(error) => {
            let words = "Roblox keeps to one window until MultiRoblox gets the lock. MultiRoblox tries again with every scan.";
            // The banner above has the same button.
            let offered = error.recovery == Some(Recovery::TakeLock);
            let button = (!offered).then(take);
            std::iter::once(meaning(words)).chain(button).collect()
        }
    };
    group("Roblox lock", Some(badge::pill(tone, words, false)), facts)
}

fn processes(s: &Ui) -> El {
    const NOT_YET: &str = "Not scanned yet";
    let pids = |key: &str, what: &str, pids: fn(&Audit) -> &[u32]| match &s.audit {
        None => panel::value(NOT_YET),
        Some(audit) if pids(audit).is_empty() => panel::value("None"),
        Some(audit) => {
            let words: Vec<String> = pids(audit).iter().map(u32::to_string).collect();
            panel::copyable_list(key, what, &words.join(", ")).mr(-7.0)
        }
    };
    let scan = s.audit.as_ref().map_or(NOT_YET.into(), |audit| {
        let took = audit.scan_took.as_secs_f64() * 1000.0;
        format!("{}, took {took:.2} ms", audit.scanned_at.format("%H:%M:%S"))
    });
    group(
        "Processes",
        None,
        vec![
            fact(
                "Launched here",
                pids("launched-pids", "process IDs launched here", |audit| {
                    &audit.launched
                }),
            ),
            fact(
                "Found running",
                pids("adopted-pids", "process IDs found running", |audit| {
                    &audit.adopted
                }),
            ),
            fact("Last scan", panel::value(scan)),
            fact(
                "Watcher",
                panel::value(if s.watching { "On" } else { "Paused" }),
            ),
        ],
    )
}

fn system(s: &Ui) -> El {
    let rights = match s.elevated {
        None => "Checking",
        Some(true) => "Administrator (elevated)",
        Some(false) => "Standard user",
    };
    let (player, path): (&str, Option<&Path>) = match &s.player {
        None => ("Looking for it", None),
        Some(PlayerStatus::Chosen(path)) => ("Set in settings", Some(path)),
        Some(PlayerStatus::ChosenMissing(path)) => ("Missing at the set path", Some(path)),
        Some(PlayerStatus::Found(path)) => ("Found automatically", Some(path)),
        Some(PlayerStatus::HandlerOnly) => ("Opens through its links", None),
        Some(PlayerStatus::Missing) => ("Not found", None),
    };
    let last = s.audit.as_ref().and_then(|audit| audit.last_error.as_ref());
    let mut facts = vec![
        fact("Running as", panel::value(rights)),
        fact("Roblox player", panel::value(player)),
    ];
    facts.extend(path.map(|path| copyable("player-path", "player path", &path.to_string_lossy())));
    facts.push(fact(
        "Last error",
        match last {
            None => panel::value("None"),
            Some(error) => copyable("last-code", "last error code", &error.code),
        },
    ));
    group("This PC", None, facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::backend::{Notice, UiCommand};
    use crate::components::log_list::tests::lines;
    use crate::error::{Action, BackendError};
    use crate::scenes;
    use rune::{Key, Runtime, clipboard};

    /// The scene with a blocked lock, seen with the drawer closed.
    fn blocked(s: &mut Ui) {
        let scene = scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "diagnostics_error_drawer");
        scene.expect("the scene exists").1(s);
        s.drawer = Drawer::Closed;
    }

    fn held(s: &mut Ui) {
        blocked(s);
        s.lock = LockStatus::Held {
            since: chrono::Local::now(),
        };
    }

    fn fail(s: &mut Ui, recovery: Recovery) {
        let code = 5;
        let error = BackendError::Os {
            action: Action::CloseClient,
            code,
        };
        let audit = s.audit.as_mut().expect("the scene has an audit");
        audit.last_error = Some(error.info(Some(recovery)));
    }

    #[test]
    fn the_log_is_on_the_page_or_in_the_drawer_but_not_in_both() {
        let (mut rt, _end) = open(WIDE, blocked);
        for opened in [false, true, false] {
            assert_eq!(shows(&rt, "log-card"), !opened);
            assert_eq!(shows(&rt, "drawer-body"), opened);
            let lists = |rt: &Runtime<Ui>| {
                let elements = rt.elements();
                let lists = elements.iter().filter(|e| e.role == "list" && !e.exiting);
                lists.count()
            };
            assert_eq!(lists(&rt), 1);
            press(&mut rt, Key::Command('`'));
        }
    }

    #[test]
    fn a_blocked_lock_says_so_once_and_offers_to_take_it_once() {
        let (mut rt, end) = open(WIDE, |s| {
            blocked(s);
            if let (LockStatus::Blocked(error), Some(audit)) = (&s.lock, &mut s.audit) {
                audit.last_error = Some(error.clone());
            }
        });
        assert!(shows(&rt, "lock-problem"));
        assert!(!shows(&rt, "last-error") && !shows(&rt, "lock-switch"));
        click(&mut rt, "lock-problem-recover");
        assert_eq!(sent(&end), [UiCommand::SetLock(true)]);
    }

    #[test]
    fn an_error_leaves_the_newest_line_in_view() {
        let (rt, _end) = open(WIDE, |s| {
            held(s);
            fail(s, Recovery::Stop(2));
            s.apply(lines(100..400), 0.0);
        });
        assert!(shows(&rt, "last-error"));
        let [_, top, _, height] = rect(&rt, "log-card");
        let [_, page, _, room] = rect(&rt, "diagnostics-page");
        assert!(
            top + height <= page + room,
            "{} of {}",
            top + height,
            page + room
        );
    }

    #[test]
    fn the_lock_is_released_and_taken_with_the_same_button() {
        let (mut rt, end) = open(WIDE, held);
        assert!(!shows(&rt, "lock-problem"));
        click(&mut rt, "lock-switch");
        // Several clients are open, so it asks first.
        settle(&mut rt);
        click(&mut rt, "confirm-yes");
        rt.update(|s, _| s.lock = LockStatus::Released);
        settle(&mut rt);
        click(&mut rt, "lock-switch");
        let asked = [UiCommand::SetLock(false), UiCommand::SetLock(true)];
        assert_eq!(sent(&end), asked);
    }

    #[test]
    fn a_scan_is_asked_for_once_until_it_is_done() {
        let (mut rt, end) = open(WIDE, held);
        click(&mut rt, "scan");
        click(&mut rt, "scan");
        assert_eq!(sent(&end), [UiCommand::Refresh]);
    }

    #[test]
    fn the_last_error_stays_only_while_its_trouble_lasts() {
        let (mut rt, end) = open(WIDE, held);
        for (recovery, lasts) in [
            (Recovery::TakeLock, false),
            // 2 runs, 5 failed, and there is no 99.
            (Recovery::Stop(2), true),
            (Recovery::Stop(5), false),
            (Recovery::Relaunch(5), true),
            (Recovery::Relaunch(2), false),
            (Recovery::Relaunch(99), false),
            (Recovery::ChoosePlayer, false),
            (Recovery::SaveSettings, true),
        ] {
            rt.update(|s, _| fail(s, recovery));
            settle(&mut rt);
            assert_eq!(shows(&rt, "last-error"), lasts, "{recovery:?}");
        }
        rt.update(|s, _| fail(s, Recovery::Stop(2)));
        settle(&mut rt);
        click(&mut rt, "last-error-recover");
        assert_eq!(sent(&end), [UiCommand::Stop(vec![2])]);
    }

    #[test]
    fn every_process_id_can_be_read() {
        let ids: Vec<u32> = (0..12).map(|n| 11_204 + n * 1_348).collect();
        let (rt, _end) = open(WIDE, |s| {
            held(s);
            s.audit.as_mut().expect("the scene has an audit").launched = ids.clone();
        });
        let words: Vec<String> = ids.iter().map(u32::to_string).collect();
        let words = words.join(", ");
        let all = rt.elements();
        let shown = all.iter().find(|e| e.text.as_deref() == Some(&*words));
        let height = shown.expect("the IDs are listed").rect[3];
        assert!(height > 30.0, "all on one line of {height}");
    }

    #[test]
    fn what_an_issue_needs_can_be_copied() {
        let (mut rt, _end) = open((WIDE.0, 1100.0), blocked);
        let board = clipboard::memory();
        rt.use_clipboard(&board);
        for (key, words) in [
            ("lock-problem-code", "ERROR_ALREADY_EXISTS (183)"),
            ("last-error-code", "CLOSED_EARLY exit 1"),
            ("last-code", "CLOSED_EARLY exit 1"),
            ("launched-pids", "18244, 9032, 23108"),
            ("adopted-pids", "21760"),
        ] {
            click(&mut rt, key);
            assert_eq!(board.text().as_deref().map(String::as_str), Some(words));
        }
        let said = rt.state.toasts.list().last().map(|toast| &toast.notice);
        let words = "Copied the process IDs found running";
        assert_eq!(said, Some(&Notice::Done(words.into())));
        click(&mut rt, "player-path");
        let path = board.text().expect("the path was copied");
        assert!(path.ends_with("RobloxPlayerBeta.exe"));
    }

    #[test]
    fn the_log_keeps_a_usable_height_in_every_window() {
        for size in [MIN_SIZE, (1000.0, 640.0), WIDE, (1600.0, 900.0)] {
            let (rt, _end) = open(size, |s| {
                blocked(s);
                fail(s, Recovery::Stop(2));
                s.apply(lines(20..400), 0.0);
            });
            assert!(shows(&rt, "lock-problem") && shows(&rt, "last-error"));
            let height = rect(&rt, "log-list")[3];
            assert!(height >= 180.0, "{height} at {size:?}");
        }
    }
}
