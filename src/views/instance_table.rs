//! The client table: header, rows, quick actions, and the bar for the checked ones.

use super::Room;
use crate::backend::InstanceView;
use crate::components::{Button, badge, icons, panel};
use crate::error::Recovery;
use crate::instance::{InstanceId, InstanceState};
use crate::motion::{self, SPRING_LAYOUT, SPRING_SNAP};
use crate::rows::{Ending, Filter, Row, SortKey, UNKNOWN};
use crate::state::{Ui, recovery_label};
use crate::theme::{row_height, theme};
use crate::util;
use rune::{
    Color, Cursor, El, GrowthSpec, Icon, Key, KeyEvent, LiveRegion, SpringPair, Transition, Tx,
    col, el, icon, row, text,
};
use rune_kit::{Checkbox, Skeleton, over};
use std::f32::consts::PI;

// Header, rows and placeholders are built from the same cells, so their columns line up.
const GAP: f32 = 12.0;
/// From the table's edge, so there is more to hit than the box itself.
const CHECK: f32 = 30.0;
const PID: f32 = 56.0;
const STATE: f32 = 120.0;
const UPTIME: f32 = 72.0;
const MEMORY: f32 = 76.0;
const QUICK: f32 = 28.0;
const ACTIONS: f32 = 4.0 * QUICK + 3.0 * 2.0;
const HEADER: f32 = 32.0;
/// The bulk bar's height.
const BAR: f32 = 44.0;
const SCROLL: &str = "client-scroll";
/// How much of the space that is left goes to the name and to the place.
const NAME_SHARE: f32 = 1.0;
const PLACE_SHARE: f32 = 1.2;

fn line(height: f32) -> El {
    row()
        .w_full()
        .h(height)
        .pr(theme().space.md)
        .gap(GAP)
        .center_y()
}

fn fixed(width: f32) -> El {
    row().w(width).center_y()
}

fn flexible(share: f32) -> El {
    row().flex_basis(0.0).grow(share).min_w(0.0).center_y()
}

pub fn view(s: &Ui, room: Room) -> El {
    let t = theme();
    let content = if !s.ready {
        loading(s, room)
    } else if s.rows.all().is_empty() {
        nothing_yet(s)
    } else if s.rows.shown().len() == 0 {
        no_match(s)
    } else {
        table(s, room)
    };
    let checked = s.rows.checked().len();
    let surface = panel::surface()
        .key("clients")
        .grow(1.0)
        .min_h(0.0)
        .padding(1.0)
        .clip_rounded(t.radius.card);
    if checked == 0 {
        return surface.child(content);
    }
    // The bar comes first for the Tab key, and has the end of the surface to itself.
    surface
        .pb(1.0 + BAR)
        .child(bulk_bar(s, checked))
        .child(content)
}

fn loading(s: &Ui, room: Room) -> El {
    let t = theme();
    let bone = |width: f32| Skeleton::new().size(width, 10.0).build(&t.kit);
    let bones = |i: usize| {
        line(row_height(s.config.interface.density))
            .key(i.to_string())
            .border_sides([0.0, 0.0, 1.0, 0.0], t.c.border_subtle)
            .child(fixed(CHECK).justify_end().child(bone(16.0)))
            .child(flexible(NAME_SHARE).child(bone(96.0)))
            .child(fixed(PID).child(bone(36.0)))
            .child(fixed(STATE).child(bone(80.0)))
            .children((!room.narrow()).then(|| flexible(PLACE_SHARE).child(bone(120.0))))
            .child(fixed(UPTIME).justify_end().child(bone(44.0)))
            .child(fixed(MEMORY).justify_end().child(bone(52.0)))
            .child(fixed(ACTIONS))
    };
    col()
        .key("loading")
        .role("status")
        .label("Looking for Roblox clients")
        .busy(true)
        .w_full()
        // Where the header goes, so nothing moves once the rows are here.
        .child(line(HEADER).border_sides([0.0, 0.0, 1.0, 0.0], t.c.border_subtle))
        .children((0..3).map(bones))
}

fn nothing_yet(s: &Ui) -> El {
    panel::empty_state(
        &icons::INSTANCES,
        "No Roblox clients yet",
        "Launch one from here, or scan for windows that are already open.",
        vec![
            Button::new("Launch first instance")
                .key("launch-first")
                .icon(&icons::LAUNCH)
                .primary()
                .on_press(|s, _| s.open_launch()),
            Button::new("Scan existing processes")
                .key("scan")
                .icon(&icons::REFRESH)
                .busy(s.refreshing)
                .on_press(|s, tx| s.refresh(tx)),
        ],
    )
}

fn no_match(s: &Ui) -> El {
    let hiding = match (s.rows.search.text.is_empty(), s.rows.filter()) {
        (false, Filter::All) => "The search hides",
        (true, _) => "The filter hides",
        (false, _) => "The search and filter hide",
    };
    let hidden = util::count(s.rows.all().len(), "client");
    panel::empty_state(
        &icons::SEARCH,
        "No client matches",
        &format!("{hiding} {hidden}."),
        vec![
            Button::new("Show all clients")
                .key("show-all-clients")
                .on_press(|s, _| s.rows.clear_filters()),
        ],
    )
}

fn table(s: &Ui, room: Room) -> El {
    let height = row_height(s.config.interface.density);
    let rows = col()
        .key("client-rows")
        .role("rowgroup")
        .w_full()
        .growth(GrowthSpec {
            spring: SPRING_LAYOUT,
            ..GrowthSpec::default()
        })
        .children(s.rows.shown().map(|row| client(s, row, room, height)));
    col()
        .key("client-table")
        .role("grid")
        .label("Clients")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .transition(motion::fade())
        .child(header(s, room))
        .child(panel::scrolling(SCROLL, rows))
}

fn header(s: &Ui, room: Room) -> El {
    let t = theme();
    let all = s.rows.all_shown_checked();
    line(HEADER)
        .role("row")
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.border_subtle)
        .child(fixed(CHECK).h_full().role("columnheader").child(tick(
            "check-all",
            "Check every shown client",
            all,
            |s, _| s.toggle_shown_rows(),
        )))
        .child(heading(s, SortKey::Name, flexible(NAME_SHARE)))
        .child(heading(s, SortKey::Pid, fixed(PID)))
        .child(heading(s, SortKey::State, fixed(STATE)))
        .children((!room.narrow()).then(|| heading(s, SortKey::Place, flexible(PLACE_SHARE))))
        .child(heading(s, SortKey::Uptime, fixed(UPTIME)))
        .child(heading(s, SortKey::Memory, fixed(MEMORY)))
        .child(
            fixed(ACTIONS).justify_end().role("columnheader").child(
                text("Actions")
                    .font(t.ty.small_label)
                    .color(t.c.text_secondary),
            ),
        )
}

/// Amounts line up on the right, where their digits can be compared. A PID is only a name.
fn is_amount(by: SortKey) -> bool {
    matches!(by, SortKey::Uptime | SortKey::Memory)
}

/// A column's name. Pressing it sorts, and pressing it again turns the order around.
fn heading(s: &Ui, by: SortKey, cell: El) -> El {
    let t = theme();
    let sort = s.rows.sort();
    let sorted = sort.by == by;
    let descending = if sorted {
        sort.descending
    } else {
        by.starts_descending()
    };
    let ink = if sorted {
        t.c.text_primary
    } else {
        t.c.text_secondary
    };
    let words = text(by.label()).font(t.ty.small_label).color(ink);
    let arrow = icon(&icons::SORT_UP, 12.0)
        .color(ink)
        .rotate(if descending { PI } else { 0.0 })
        .rotate_motion(SPRING_LAYOUT)
        .group_opacity(if sorted { 1.0 } else { 0.0 }, 1.0)
        .a11y_hidden();
    let cell = cell
        .key(by.label())
        .role("columnheader")
        .sorted(sorted.then_some(!descending))
        .h_full()
        .gap(2.0)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, -2.0, t.c.border_focus)
        .radius(t.radius.control)
        .on_press(move |s: &mut Ui| s.rows.sort_by(by));
    if is_amount(by) {
        cell.justify_end().child(arrow).child(words)
    } else {
        cell.child(words).child(arrow)
    }
}

/// `None` when only some are checked.
fn tick(
    key: &str,
    label: &str,
    on: Option<bool>,
    toggle: impl Fn(&mut Ui, &mut Tx) + 'static,
) -> El {
    let mut tick = Checkbox::new(on == Some(true))
        .label(label)
        .hide_label()
        .on_toggle_tx(toggle);
    if on.is_none() {
        tick = tick.indeterminate(true).icon(&icons::MINUS);
    }
    tick.build(&theme().kit)
        .key(key)
        .w_full()
        .h_full()
        .pl(theme().space.md)
}

fn row_key(id: InstanceId) -> String {
    format!("client-{id}")
}

fn client(s: &Ui, row: &Row, room: Room, height: f32) -> El {
    let t = theme();
    let id = row.id();
    let view = &row.view;
    let checked = s.rows.is_checked(id);
    // Opaque, so rows that pass each other while the order changes stay readable.
    let tinted = |tint: Color| over(tint, t.c.bg_surface);
    let (fill, hover) = if checked {
        (
            tinted(t.c.accent.alpha(0.10)),
            tinted(t.c.accent.alpha(0.16)),
        )
    } else {
        (t.c.bg_surface, tinted(t.c.bg_elevated.alpha(0.6)))
    };
    let mark = checked.then(|| {
        el().key("mark")
            .pin(Some(0.0), Some(0.0), None, Some(0.0))
            .w(2.0)
            .fill(t.c.accent)
            .transition(motion::fade())
            .a11y_hidden()
    });
    line(height)
        .key(row_key(id))
        .role("row")
        .label(format!("{}, {}", view.label, view.state.label()))
        .checked(checked)
        .fill(fill)
        .hover_fill(hover)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.border_subtle)
        .motion(SPRING_SNAP)
        .hover_motion(SPRING_SNAP, SPRING_SNAP)
        .transition(motion::fade())
        .arrives_whole()
        .cursor(Cursor::Default)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.c.border_focus)
        .on_double_press(move |s: &mut Ui| s.inspect(id))
        .on_key(move |s: &mut Ui, event, tx| on_row_key(s, id, event, tx))
        .child(fixed(CHECK).h_full().role("gridcell").child(tick(
            &format!("check-{id}"),
            &format!("Check {}", view.label),
            Some(checked),
            move |s, tx| toggle(s, id, tx),
        )))
        .child(name(view, room))
        .child(
            fixed(PID)
                .role("gridcell")
                .child(figure(&row.pid, t.c.text_secondary)),
        )
        .child(
            fixed(STATE)
                .role("gridcell")
                .child(badge::state_badge(&view.state)),
        )
        .children(facts(row, room))
        .child(actions(view))
        // Last, because a cell's place in the row is what it is known by.
        .children(mark)
}

/// The bulk bar comes with the first check and goes with the last. If this row is where the bar
/// comes in, the list moves up with it.
fn toggle(s: &mut Ui, id: InstanceId, tx: &mut Tx) {
    let bar = |s: &Ui| {
        if s.rows.checked().is_empty() {
            0.0
        } else {
            BAR
        }
    };
    let before = bar(s);
    s.toggle_row(id);
    let taken = bar(s) - before;
    let Some(above) = s.rows.shown().position(|row| row.id() == id) else {
        return;
    };
    let end = (above + 1) as f32 * row_height(s.config.interface.density);
    tx.read_scroll_offset(SCROLL, move |_: &mut Ui, at, tx| {
        let Some(at) = at else { return };
        let y = end - (at.viewport[1] - taken);
        if y > at.offset[1] {
            tx.scroll_to_with(SCROLL, 0.0, y, SPRING_LAYOUT);
        }
    });
}

/// Up, Down, Home and End move between rows from anywhere in one. Space checks and Enter inspects
/// only while the row itself has the focus, because its buttons use those keys too.
fn on_row_key(s: &mut Ui, id: InstanceId, event: &KeyEvent, tx: &mut Tx) -> bool {
    let on_row = tx.focused() == Some(row_key(id).as_str());
    match &event.key {
        Key::Enter if on_row => s.inspect(id),
        Key::Text(typed) if on_row && typed == " " => toggle(s, id, tx),
        Key::Up | Key::Down | Key::Home | Key::End => {
            let ids: Vec<InstanceId> = s.rows.shown().map(Row::id).collect();
            let at = ids.iter().position(|shown| *shown == id).unwrap_or(0);
            let last = ids.len().saturating_sub(1);
            let to = match event.key {
                Key::Up => at.saturating_sub(1),
                Key::Down => (at + 1).min(last),
                Key::Home => 0,
                _ => last,
            };
            if let Some(id) = ids.get(to) {
                tx.focus(row_key(*id), true);
                tx.scroll_into_view(row_key(*id));
            }
        }
        _ => return false,
    }
    true
}

fn found_running(short: bool) -> El {
    badge::tag(if short { "Found" } else { "Found running" })
        .help("It was already open, so MultiRoblox added it without launching it")
}

fn name(view: &InstanceView, room: Room) -> El {
    let t = theme();
    flexible(NAME_SHARE)
        .role("gridcell")
        .gap(t.space.sm)
        .child(
            text(view.label.as_str())
                .font(t.ty.label)
                .color(t.c.text_primary)
                .shrink()
                .truncate()
                .help_when_truncated(view.label.as_str()),
        )
        // Without a place column, the name is what is left to carry it.
        .children((view.adopted && room.narrow()).then(|| found_running(true)))
}

fn figure(words: &str, ink: Color) -> El {
    let t = theme();
    let ink = if words == UNKNOWN {
        t.c.text_muted
    } else {
        ink
    };
    text(words).font(t.ty.number).color(ink)
}

fn amount(words: &str, width: f32) -> El {
    fixed(width)
        .role("gridcell")
        .justify_end()
        .child(figure(words, theme().c.text_primary))
}

fn place(row: &Row) -> El {
    let t = theme();
    let known = row.view.place.is_some();
    let adopted = row.view.adopted;
    // Being found explains why the place isn't known.
    let words = (known || !adopted).then(|| {
        text(row.place.as_str())
            .font(t.ty.body)
            .color(if known {
                t.c.text_secondary
            } else {
                t.c.text_muted
            })
            .shrink()
            .truncate()
            .help_when_truncated(row.place.as_str())
    });
    rune::row()
        .shrink()
        .min_w(0.0)
        .gap(t.space.sm)
        .center_y()
        .children(words)
        .children(adopted.then(|| found_running(false)))
}

/// Place, uptime and memory. A client that has ended has no figures, so why it ended takes over
/// their columns.
fn facts(row: &Row, room: Room) -> Vec<El> {
    if let Some(ending) = &row.ending {
        let figures = UPTIME + GAP + MEMORY;
        let cell = if room.narrow() {
            fixed(figures).justify_end()
        } else {
            flexible(PLACE_SHARE)
                .flex_basis(figures + GAP)
                .gap(GAP)
                .justify_between()
                .child(place(row))
        };
        return vec![cell.role("gridcell").key("ending").child(why(ending))];
    }
    let mut cells = Vec::with_capacity(3);
    if !room.narrow() {
        cells.push(
            flexible(PLACE_SHARE)
                .role("gridcell")
                .key("place")
                .child(place(row)),
        );
    }
    cells.push(amount(&row.uptime, UPTIME).key("uptime"));
    cells.push(amount(&row.memory, MEMORY).key("memory"));
    cells
}

fn why(ending: &Ending) -> El {
    let t = theme();
    let words = text(ending.words.as_str())
        .font(t.ty.small)
        .color(t.c.text_primary)
        .shrink()
        .truncate();
    match &ending.detail {
        Some(detail) => words.help(detail.as_str()),
        None => words.help_when_truncated(ending.words.as_str()),
    }
}

/// One of the icon buttons at the end of a row.
fn quick(
    key: &str,
    id: InstanceId,
    label: String,
    picture: &'static Icon,
    blocked: Option<&str>,
    act: impl Fn(&mut Ui, &mut Tx) + 'static,
) -> El {
    let open = blocked.is_none();
    let button = Button::new(label)
        .key(format!("{key}-{id}"))
        .icon(picture)
        .icon_only(true)
        .quiet()
        .small()
        .blocked(blocked)
        .on_press(act);
    if open {
        // The usual hover fill is the hovered row's own colour.
        button
            .hover_fill(Color::WHITE.alpha(0.08))
            .press_fill(Color::WHITE.alpha(0.14))
    } else {
        button
    }
}

fn no_window(view: &InstanceView) -> Option<&'static str> {
    if view.has_window {
        return None;
    }
    Some(match view.state {
        InstanceState::Queued | InstanceState::PreparingLock | InstanceState::Spawning => {
            "Its window hasn't opened yet"
        }
        InstanceState::Running | InstanceState::Stopping => "It has no window to bring forward",
        InstanceState::Idle => "It hasn't been started",
        InstanceState::Exited(_) | InstanceState::Failed(_) => "It isn't running any more",
    })
}

fn recovery_icon(recovery: Recovery) -> &'static Icon {
    match recovery {
        Recovery::Relaunch(_) => &icons::LAUNCH,
        Recovery::Stop(_) => &icons::STOP,
        Recovery::TakeLock => &icons::LOCK,
        Recovery::SaveSettings => &icons::CHECK,
        Recovery::Refresh => &icons::REFRESH,
        Recovery::OpenLogs => &icons::DIAGNOSTICS,
        Recovery::ChoosePlayer => &icons::FOLDER,
        Recovery::ExportAgain => &icons::EXPORT,
    }
}

fn actions(view: &InstanceView) -> El {
    let id = view.id;
    let name = &view.label;
    fixed(ACTIONS)
        .key("actions")
        .role("gridcell")
        .gap(2.0)
        .child(focus_or_recover(view))
        .child(restart(view))
        .child(stop_or_dismiss(view))
        .child(quick(
            "inspect",
            id,
            format!("Inspect {name}"),
            &icons::INSPECT,
            None,
            move |s, _| s.inspect(id),
        ))
}

/// A failure may need another step before launching again can work. It takes the place of Focus,
/// which has nothing to focus then.
fn focus_or_recover(view: &InstanceView) -> El {
    let id = view.id;
    let name = &view.label;
    let step = match &view.state {
        InstanceState::Failed(error) => error
            .recovery
            .filter(|recovery| !matches!(recovery, Recovery::Relaunch(_))),
        InstanceState::Idle
        | InstanceState::Queued
        | InstanceState::PreparingLock
        | InstanceState::Spawning
        | InstanceState::Running
        | InstanceState::Stopping
        | InstanceState::Exited(_) => None,
    };
    match step {
        Some(recovery) => quick(
            "recover",
            id,
            format!("{} for {name}", recovery_label(recovery)),
            recovery_icon(recovery),
            None,
            move |s, tx| s.recover(recovery, tx),
        ),
        None => quick(
            "focus",
            id,
            format!("Focus {name}"),
            &icons::FOCUS,
            no_window(view),
            move |s, tx| s.focus_client(id, tx),
        ),
    }
}

fn restart(view: &InstanceView) -> El {
    let id = view.id;
    let name = &view.label;
    let act = move |s: &mut Ui, tx: &mut Tx| s.restart(vec![id], tx);
    match &view.state {
        InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => quick(
            "restart",
            id,
            format!("Launch {name} again"),
            &icons::LAUNCH,
            None,
            act,
        ),
        InstanceState::Running if view.adopted => quick(
            "restart",
            id,
            format!("Restart {name}"),
            &icons::RESTART,
            None,
            act,
        )
        .help(format!(
            "Restart {name}. It opens Roblox home, because its place isn't known"
        )),
        state => {
            let blocked = match state {
                InstanceState::Stopping => Some("It is closing"),
                InstanceState::Running => None,
                _ => Some("It is still starting"),
            };
            quick(
                "restart",
                id,
                format!("Restart {name}"),
                &icons::RESTART,
                blocked,
                act,
            )
        }
    }
}

fn stop_or_dismiss(view: &InstanceView) -> El {
    let id = view.id;
    let name = &view.label;
    if view.state.is_finished() {
        return quick(
            "dismiss",
            id,
            format!("Dismiss {name}"),
            &icons::CLOSE,
            None,
            move |s, tx| s.dismiss(vec![id], tx),
        )
        .help(format!("Take {name} off the list"));
    }
    let stop = move |s: &mut Ui, tx: &mut Tx| s.stop(vec![id], tx);
    if view.state == InstanceState::Stopping {
        return Button::new(format!("Terminate {name}"))
            .key(format!("stop-{id}"))
            .icon_only(true)
            .quiet()
            .small()
            .busy(true)
            .help("It is closing")
            .on_press(stop);
    }
    let blocked = (!view.state.can_stop())
        .then_some("It hasn't started yet. The queue page can cancel its launch.");
    quick(
        "stop",
        id,
        format!("Terminate {name}"),
        &icons::STOP,
        blocked,
        stop,
    )
}

/// Slides in at the end of the table, so the rows above it stay where they are.
fn bulk_bar(s: &Ui, checked: usize) -> El {
    let t = theme();
    let none = |fits: fn(&InstanceState) -> bool| {
        s.rows
            .checked_where(fits)
            .is_empty()
            .then_some("None of the checked clients is running")
    };
    let rise = Transition::offset(0.0, BAR).springs(SpringPair::new(SPRING_LAYOUT, SPRING_SNAP));
    row()
        .key("bulk-bar")
        .role("toolbar")
        .label("Checked clients")
        .pin(Some(1.0), None, Some(1.0), Some(1.0))
        // Over the rows while they still make room for it.
        .paint_order(1)
        .h(BAR)
        .px(t.space.md)
        .gap(t.space.xs)
        .center_y()
        .fill(t.c.bg_elevated)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.c.border_subtle)
        .transition(rise)
        .child(
            text(format!("{checked} checked"))
                .font(t.ty.small_number)
                .color(t.c.text_primary)
                .pr(t.space.sm)
                .live_region(LiveRegion::Polite),
        )
        .child(
            Button::new("Launch selected")
                .key("launch-selected")
                .icon(&icons::LAUNCH)
                .quiet()
                .small()
                .blocked(s.launch_checked_blocked())
                .on_press(|s, tx| s.launch_checked(tx)),
        )
        .child(
            Button::new("Restart selected")
                .key("restart-selected")
                .icon(&icons::RESTART)
                .quiet()
                .small()
                .blocked(none(is_running))
                .on_press(|s, tx| {
                    let ids = s.rows.checked_where(is_running);
                    s.restart(ids, tx);
                }),
        )
        .child(
            Button::new("Terminate selected")
                .key("terminate-selected")
                .icon(&icons::STOP)
                .quiet()
                .small()
                .blocked(none(InstanceState::can_stop))
                .on_press(|s, tx| {
                    let ids = s.rows.checked_where(InstanceState::can_stop);
                    s.stop(ids, tx);
                }),
        )
        .child(row().grow(1.0))
        .child(
            Button::new("Clear selection")
                .key("clear-selection")
                .icon(&icons::CLOSE)
                .quiet()
                .small()
                .keys(&["Esc"])
                .on_press(|s, _| s.clear_checked_rows()),
        )
}

fn is_running(state: &InstanceState) -> bool {
    *state == InstanceState::Running
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::backend::{Snapshot, UiCommand, UiEvent};
    use crate::error::{BackendError, ErrorInfo};
    use crate::instance::{ExitCause, ExitInfo};
    use crate::scenes::instances_populated;
    use crate::state::Modal;
    use crate::worker::WorkerEnd;
    use rune::Runtime;

    /// Sends the worker's next report: the last one after `edit`. The next frame takes it in.
    pub fn report(rt: &Runtime<Ui>, end: &WorkerEnd, edit: impl FnOnce(&mut Snapshot)) {
        let s = &rt.state;
        let mut next = Snapshot {
            instances: s.rows.all().iter().map(|row| row.view.clone()).collect(),
            lock: s.lock.clone(),
            watching: s.watching,
            batch: s.batch.clone(),
            held: s.held,
        };
        edit(&mut next);
        end.events
            .try_send(UiEvent::Snapshot(Box::new(next)))
            .unwrap();
    }

    pub fn says(rt: &Runtime<Ui>, words: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    /// The ids of the rows, from top to bottom.
    pub fn order(rt: &Runtime<Ui>) -> Vec<InstanceId> {
        let mut rows: Vec<(f32, InstanceId)> = rt
            .elements()
            .iter()
            .filter(|e| !e.exiting && e.role == "row")
            .filter_map(|e| {
                let id = e.key.as_deref()?.strip_prefix("client-")?;
                Some((e.rect[1], id.parse().ok()?))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, id)| id).collect()
    }

    fn blocked(rt: &Runtime<Ui>, key: &str) -> bool {
        rt.elements()
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("nothing is keyed {key}"))
            .disabled
    }

    fn focused(rt: &Runtime<Ui>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    /// Two quick presses `x` points into an element.
    fn double_press(rt: &mut Runtime<Ui>, key: &str, x: f32) {
        let [left, top, _, height] = rect(rt, key);
        for _ in 0..2 {
            rt.pointer_down(left + x, top + height / 2.0);
            rt.pointer_up(left + x, top + height / 2.0);
        }
        settle(rt);
    }

    fn inspected(rt: &Runtime<Ui>) -> Option<InstanceId> {
        match &rt.state.modal {
            Some(Modal::Inspect(open)) => Some(open.id),
            _ => None,
        }
    }

    /// How far down a row is drawn in each of the next frames.
    fn travel(rt: &mut Runtime<Ui>, id: InstanceId) -> Vec<f32> {
        (0..45)
            .map(|_| {
                rt.frame(1.0 / 60.0);
                rt.presented(&row_key(id)).unwrap().0[1]
            })
            .collect()
    }

    fn slides(from: f32, travel: &[f32]) -> bool {
        let to = *travel.last().unwrap();
        assert!((from - to).abs() > 20.0, "it has to end up somewhere else");
        travel
            .iter()
            .any(|y| (y - from).abs() > 2.0 && (y - to).abs() > 2.0)
    }

    #[test]
    fn quick_actions_send_their_commands() {
        let (mut rt, end) = open(WIDE, instances_populated);
        for (key, command) in [
            ("focus-1", UiCommand::Focus(1)),
            ("restart-1", UiCommand::Restart(vec![1])),
            ("stop-1", UiCommand::Stop(vec![1])),
            ("stop-4", UiCommand::Stop(vec![4])),
            ("restart-5", UiCommand::Restart(vec![5])),
            ("dismiss-6", UiCommand::Dismiss(vec![6])),
        ] {
            click(&mut rt, key);
            assert_eq!(sent(&end), [command], "{key}");
        }
        click(&mut rt, "inspect-2");
        assert_eq!(inspected(&rt), Some(2));
    }

    #[test]
    fn actions_are_named_after_their_client() {
        let (rt, _end) = open(WIDE, instances_populated);
        for name in [
            "Focus Main",
            "Restart Main",
            "Terminate Main",
            "Inspect Main",
            "Launch Farm 2 again",
            "Dismiss Farm 2",
        ] {
            assert_eq!(rt.find_all_by_role("button", name).len(), 1, "{name}");
        }
        assert_eq!(rt.find_all_by_role("checkbox", "Check Main").len(), 1);
    }

    #[test]
    fn actions_that_make_no_sense_are_blocked() {
        let (mut rt, end) = open(WIDE, instances_populated);
        report(&rt, &end, |next| {
            next.instances[0].state = InstanceState::Queued;
            next.instances[1].state = InstanceState::Stopping;
        });
        settle(&mut rt);
        assert_eq!(rt.a11y_audit(), []);
        // Queued, closing, still starting, failed.
        for key in ["restart-1", "stop-1", "restart-2", "stop-2"] {
            assert!(blocked(&rt, key), "{key}");
            let _ = rt.try_click(key);
        }
        for key in ["focus-4", "restart-4", "focus-5"] {
            assert!(blocked(&rt, key), "{key}");
            let _ = rt.try_click(key);
        }
        settle(&mut rt);
        assert!(sent(&end).is_empty());
        assert!(!blocked(&rt, "stop-4"), "a client that is starting can go");
    }

    #[test]
    fn a_failure_offers_its_own_way_out() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let locked = BackendError::LockHeldElsewhere.info(Some(Recovery::TakeLock));
        report(&rt, &end, |next| {
            next.instances[4].state = InstanceState::Failed(locked);
        });
        settle(&mut rt);
        assert!(!shows(&rt, "focus-5"));
        assert_eq!(
            rt.find_all_by_role("button", "Take the lock for Farm 2")
                .len(),
            1
        );
        click(&mut rt, "recover-5");
        assert_eq!(sent(&end), [UiCommand::SetLock(true)]);
        assert!(shows(&rt, "restart-5"), "launching again stays possible");
    }

    #[test]
    fn rows_say_how_a_client_ended_and_where_it_came_from() {
        let (mut rt, end) = open(WIDE, instances_populated);
        assert!(says(&rt, "Roblox closed before its window opened"));
        assert!(says(&rt, "Trying again soon (1 of 3)"));
        assert!(says(&rt, "Found running"));
        report(&rt, &end, |next| {
            next.instances[2].place = Some("Place 42".into());
            next.instances[2].state = InstanceState::Exited(ExitInfo {
                code: Some(0),
                cause: ExitCause::Closed,
            });
        });
        settle(&mut rt);
        assert!(says(&rt, "Place 42") && says(&rt, "Found running"));
    }

    #[test]
    fn the_place_column_leaves_first() {
        let (rt, _end) = open(WIDE, instances_populated);
        assert!(shows(&rt, "Place"));
        let (rt, _end) = open(MIN_SIZE, instances_populated);
        assert!(!shows(&rt, "Place"));
        assert!(!says(&rt, "Place 920587237"));
        assert!(says(&rt, "Found"), "how it got here moves to the name");
    }

    #[test]
    fn headers_sort_and_turn_the_order_around() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        assert_eq!(order(&rt), [1, 2, 3, 4, 5, 6]);
        let used = |rt: &Runtime<Ui>| -> Vec<u64> {
            let memory = |id| rt.state.rows.get(id).unwrap().view.memory;
            order(rt).into_iter().map_while(memory).collect()
        };
        click(&mut rt, "Memory");
        let biggest_first = used(&rt);
        assert!(biggest_first.is_sorted_by(|a, b| a > b));
        assert_eq!(biggest_first.len(), 4, "unknown ones come last");
        click(&mut rt, "Memory");
        assert!(used(&rt).is_sorted());
        assert_eq!(used(&rt).len(), 4, "in this direction too");
        click(&mut rt, "Name");
        assert_eq!(order(&rt), [4, 5, 1, 3, 6, 2]);
        for key in ["PID", "State", "Place", "Uptime"] {
            let before = order(&rt);
            click(&mut rt, key);
            click(&mut rt, key);
            assert_ne!(order(&rt), before, "{key}");
        }
    }

    #[test]
    fn rows_slide_when_the_order_changes() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        let from = rect(&rt, "client-1")[1];
        rt.click("sort-direction");
        let travel = travel(&mut rt, 1);
        assert!(slides(from, &travel), "{travel:?}");
    }

    #[test]
    fn rows_close_the_gap_a_client_leaves() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let from = rect(&rt, "client-3")[1];
        let gap = rect(&rt, "client-2")[1];
        report(&rt, &end, |next| {
            next.instances.remove(1);
        });
        let travel = travel(&mut rt, 3);
        assert!(slides(from, &travel), "{travel:?}");
        assert!((travel.last().unwrap() - gap).abs() < 0.5);
        assert_eq!(order(&rt), [1, 3, 4, 5, 6]);
    }

    #[test]
    fn a_new_client_grows_in() {
        let (mut rt, end) = open(WIDE, instances_populated);
        // The newest first.
        click(&mut rt, "sort-direction");
        let from = rect(&rt, "client-2")[1];
        report(&rt, &end, |next| {
            let new = InstanceView {
                id: 9,
                label: "New".into(),
                ..next.instances[0].clone()
            };
            next.instances.push(new);
        });
        let faint = {
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            rt.presented("client-9").unwrap().1
        };
        assert!(faint < 0.9, "{faint}");
        let travel = travel(&mut rt, 2);
        assert!(slides(from, &travel), "{travel:?}");
        assert!(rt.presented("client-9").unwrap().1 > 0.99);
    }

    #[test]
    fn reduce_motion_lands_everything_at_once() {
        let (mut rt, end) = open(WIDE, |s| {
            s.config.interface.reduce_motion = true;
            instances_populated(s);
        });
        report(&rt, &end, |next| {
            next.instances.remove(0);
        });
        let travel = travel(&mut rt, 2);
        let last = *travel.last().unwrap();
        assert!(travel.iter().all(|y| (y - last).abs() < 0.5), "{travel:?}");
    }

    #[test]
    fn the_bulk_bar_acts_on_every_checked_client_it_can() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let first = rect(&rt, "client-1");
        assert!(!shows(&rt, "bulk-bar"));
        click(&mut rt, "check-all");
        assert!(says(&rt, "6 checked"));
        assert_eq!(rect(&rt, "client-1"), first, "the table stays put");
        for (key, command) in [
            ("launch-selected", UiCommand::Restart(vec![5, 6])),
            ("restart-selected", UiCommand::Restart(vec![1, 2, 3])),
            ("terminate-selected", UiCommand::Stop(vec![1, 2, 3, 4])),
        ] {
            click(&mut rt, key);
            assert_eq!(sent(&end), [command], "{key}");
        }
        click(&mut rt, "clear-selection");
        assert!(!shows(&rt, "bulk-bar"));
        assert!(rt.state.rows.checked().is_empty());
    }

    #[test]
    fn bulk_actions_without_a_fitting_client_are_blocked() {
        let (mut rt, end) = open(WIDE, instances_populated);
        click(&mut rt, "check-5");
        assert!(!blocked(&rt, "launch-selected"));
        for key in ["restart-selected", "terminate-selected"] {
            assert!(blocked(&rt, key), "{key}");
            let _ = rt.try_click(key);
        }
        click(&mut rt, "check-5");
        click(&mut rt, "check-1");
        assert!(blocked(&rt, "launch-selected"));
        assert!(sent(&end).is_empty());
    }

    /// The scene's clients and 30 more like the first, so the list has to scroll.
    fn crowd(rt: &mut Runtime<Ui>, end: &WorkerEnd) {
        report(rt, end, |next| {
            let main = next.instances[0].clone();
            next.instances
                .extend((10..40).map(|id| InstanceView { id, ..main.clone() }));
        });
        settle(rt);
    }

    #[test]
    fn ticking_a_row_leaves_a_scrolled_list_alone() {
        let (mut rt, end) = open(MIN_SIZE, instances_populated);
        crowd(&mut rt, &end);
        rt.update(|_, tx| tx.focus("client-1", true));
        press(&mut rt, Key::End);
        assert_eq!(focused(&rt).as_deref(), Some("client-39"));
        let before = rect(&rt, "client-34");
        assert!(before[1] < MIN_SIZE.1, "the end has to be in view");
        click(&mut rt, "check-34");
        assert!(rt.state.rows.is_checked(34));
        assert_eq!(rect(&rt, "client-34"), before);
    }

    #[test]
    fn the_focused_row_stays_clear_of_the_bulk_bar() {
        let (mut rt, end) = open(MIN_SIZE, instances_populated);
        crowd(&mut rt, &end);
        click(&mut rt, "check-1");
        rt.update(|_, tx| tx.focus("client-1", true));
        settle(&mut rt);
        let bar = rect(&rt, "bulk-bar")[1];
        for _ in 0..8 {
            press(&mut rt, Key::Down);
            let row = focused(&rt).unwrap();
            let [_, top, _, height] = rect(&rt, &row);
            assert!(top + height <= bar, "{row} ends at {}, {bar}", top + height);
        }
        press(&mut rt, Key::End);
        let [_, top, _, height] = rect(&rt, "client-39");
        assert!(top + height <= bar, "{} under {bar}", top + height);
    }

    #[test]
    fn a_ticked_row_never_hides_behind_the_bulk_bar() {
        let (mut rt, _end) = open(MIN_SIZE, instances_populated);
        let [_, top, _, height] = rect(&rt, "client-6");
        click(&mut rt, "check-6");
        let bar = rect(&rt, "bulk-bar")[1];
        assert!(top + height > bar, "the bar has to come up over it");
        let [_, top, _, height] = rect(&rt, "client-6");
        assert!(top + height <= bar, "{} under {bar}", top + height);
        click(&mut rt, "inspect-6");
        assert_eq!(inspected(&rt), Some(6));
    }

    #[test]
    fn checkboxes_are_easy_to_hit() {
        for size in [WIDE, MIN_SIZE] {
            let (rt, _end) = open(size, |s| {
                s.config.interface.density = crate::config::Density::Compact;
                instances_populated(s);
            });
            let [.., width, height] = rect(&rt, "check-1");
            assert!(width >= 24.0 && height >= 24.0, "{width} by {height}");
        }
    }

    #[test]
    fn rows_work_from_the_keyboard() {
        let (mut rt, end) = open(WIDE, instances_populated);
        rt.update(|_, tx| tx.focus("client-1", true));
        settle(&mut rt);
        press(&mut rt, Key::Up);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("client-1"),
            "already at the top"
        );
        press(&mut rt, Key::Down);
        assert_eq!(focused(&rt).as_deref(), Some("client-2"));
        press(&mut rt, Key::Text(" ".into()));
        assert!(rt.state.rows.is_checked(2));
        press(&mut rt, Key::End);
        assert_eq!(focused(&rt).as_deref(), Some("client-6"));
        press(&mut rt, Key::Enter);
        assert_eq!(inspected(&rt), Some(6));

        // Inside a row, its buttons keep Enter and Space.
        press(&mut rt, Key::Escape);
        rt.update(|_, tx| tx.focus("focus-2", true));
        settle(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(sent(&end), [UiCommand::Focus(2)]);
        assert_eq!(inspected(&rt), None);
        press(&mut rt, Key::Home);
        assert_eq!(focused(&rt).as_deref(), Some("client-1"));
    }

    #[test]
    fn focus_stays_in_the_row_while_its_buttons_change() {
        let (mut rt, end) = open(WIDE, instances_populated);
        rt.update(|_, tx| tx.focus("stop-1", true));
        settle(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(sent(&end), [UiCommand::Stop(vec![1])]);
        for state in [
            InstanceState::Stopping,
            InstanceState::Exited(ExitInfo {
                code: Some(1),
                cause: ExitCause::Closed,
            }),
        ] {
            report(&rt, &end, |next| next.instances[0].state = state);
            settle(&mut rt);
            let path = rt.elements().into_iter().find(|e| e.focused).unwrap().path;
            assert!(path.contains("/client-1"), "{path}");
        }
    }

    #[test]
    fn a_double_press_inspects_but_not_on_a_button() {
        let (mut rt, end) = open(WIDE, instances_populated);
        double_press(&mut rt, "focus-1", 14.0);
        assert_eq!(sent(&end), [UiCommand::Focus(1), UiCommand::Focus(1)]);
        assert_eq!(inspected(&rt), None);
        double_press(&mut rt, "client-2", 80.0);
        assert_eq!(inspected(&rt), Some(2));
    }

    #[test]
    fn a_single_press_on_a_row_changes_nothing() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let [x, y, ..] = rect(&rt, "client-2");
        rt.pointer_down(x + 80.0, y + 20.0);
        rt.pointer_up(x + 80.0, y + 20.0);
        settle(&mut rt);
        assert_eq!(inspected(&rt), None);
        assert!(rt.state.rows.checked().is_empty());
        assert!(sent(&end).is_empty());
    }

    #[test]
    fn an_empty_list_offers_a_launch_and_a_scan() {
        let (mut rt, end) = open(WIDE, |s| {
            instances_populated(s);
        });
        report(&rt, &end, |next| next.instances.clear());
        settle(&mut rt);
        assert!(shows(&rt, "empty-state") && !shows(&rt, "client-table"));
        click(&mut rt, "scan");
        assert_eq!(sent(&end), [UiCommand::Refresh]);
        assert!(blocked(&rt, "scan"), "one scan at a time");
        click(&mut rt, "launch-first");
        assert!(matches!(rt.state.modal, Some(Modal::Launch(_))));
    }

    #[test]
    fn before_the_first_report_nothing_is_claimed() {
        let (mut rt, end) = open(WIDE, |_| {});
        assert!(shows(&rt, "loading") && !shows(&rt, "empty-state"));
        assert!(says(&rt, "Looking for clients"));
        report(&rt, &end, |_| {});
        settle(&mut rt);
        assert!(shows(&rt, "empty-state") && !shows(&rt, "loading"));
    }

    #[test]
    fn errors_carry_their_cause_to_the_row() {
        let ErrorInfo { summary, cause, .. } = BackendError::ClientMissing.info(None);
        let (rt, _end) = open(WIDE, instances_populated);
        let row = rt.state.rows.get(5).unwrap();
        let detail = row.ending.as_ref().unwrap().detail.as_deref().unwrap();
        assert!(detail.contains("handed over to a client"), "{detail}");
        assert!(!detail.contains(&summary) && !detail.contains(&cause));
    }
}
