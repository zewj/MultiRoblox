//! The batch that is being launched: how far it is, and where each client is on its way.

use super::Room;
use super::progress::{Phase, Progress};
use crate::backend::InstanceView;
use crate::components::{Button, badge, icons, panel};
use crate::error::Recovery;
use crate::instance::InstanceState;
use crate::motion::{self, SPRING_LAYOUT, SPRING_SNAP};
use crate::rows::Row;
use crate::state::{Modal, Ui, recovery_label};
use crate::theme::{Tone, theme};
use crate::util;
use crate::views::client_actions::first_step;
use rune::{Align, El, GrowthSpec, LiveRegion, col, el, icon, row, text};

const STAGES: [&str; 4] = ["Queued", "Preparing lock", "Starting", "Result"];
const RESULT: usize = STAGES.len() - 1;
const ROW_HEIGHT: f32 = 44.0;

fn clients(s: &Ui) -> Vec<&Row> {
    s.batch.iter().filter_map(|id| s.rows.get(*id)).collect()
}

pub fn card(s: &Ui, room: Room) -> El {
    let clients = clients(s);
    if clients.is_empty() {
        return panel::surface().child(panel::empty_state(
            &icons::QUEUE,
            "The queue is empty",
            "Launch several clients to follow them here, or use \"Add to queue\" on a profile \
             to start it later.",
            vec![
                Button::new("Launch clients")
                    .key("queue-launch")
                    .icon(&icons::LAUNCH)
                    .primary()
                    .on_press(|s, _| s.open_launch()),
            ],
        ));
    }

    let t = theme();
    let progress = Progress::of(&clients);
    let stage = if room.narrow() { 108.0 } else { 140.0 };
    panel::surface().child(
        col()
            .w_full()
            .padding(t.space.lg)
            .gap(t.space.md)
            .child(header(s, &clients, &progress))
            .child(overview(&clients, &progress, s.held))
            .child(
                col().w_full().child(stage_names(stage)).child(
                    col()
                        .key("queue-list")
                        .role("list")
                        .label("Clients in this batch")
                        .w_full()
                        .growth(GrowthSpec {
                            spring: SPRING_LAYOUT,
                            ..GrowthSpec::default()
                        })
                        .children(clients.iter().map(|row| client(s, row, stage))),
                ),
            ),
    )
}

fn header(s: &Ui, clients: &[&Row], progress: &Progress) -> El {
    let t = theme();
    let waiting = clients
        .iter()
        .any(|row| row.view.retry.is_some() || row.view.state.is_waiting());
    let cancelling = "Cancelling never closes clients that have started.";
    let detail = match s.held {
        _ if progress.is_over() => {
            "This is the last batch. It stays here until the next launch.".to_owned()
        }
        0 => cancelling.to_owned(),
        held => format!("{} on hold. {cancelling}", util::count(held, "client")),
    };
    let start = (s.held > 0).then(|| {
        Button::new("Start queue")
            .key("start-queue")
            .icon(&icons::LAUNCH)
            .primary()
            .on_press(|s, tx| s.start_queue(tx))
    });
    let cancel = Button::new("Cancel queue")
        .key("cancel-queue")
        .icon(&icons::CLOSE)
        .blocked((!waiting).then_some("Nothing is waiting to start"))
        .on_press(|s, tx| s.cancel_queue(tx));
    row()
        .w_full()
        .gap(t.space.lg)
        .justify_between()
        .items_start()
        .child(
            col()
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Live queue")
                        .role("heading")
                        .font(t.ty.heading)
                        .color(t.c.text_primary),
                )
                .child(
                    text(detail)
                        .font(t.ty.small)
                        .color(t.c.text_secondary)
                        .wrap(),
                ),
        )
        .child(row().gap(t.space.sm).children(start).child(cancel))
}

/// Solid once its turn has come, an empty ring until then.
fn mark(tone: Option<Tone>) -> El {
    let t = theme();
    let mark = el()
        .radius(t.radius.round)
        .motion(SPRING_SNAP)
        .a11y_hidden();
    match tone {
        Some(tone) => mark.fill(tone.hue()),
        None => mark.fill(t.c.bg_surface).border(1.0, t.c.border_control),
    }
}

/// How far the batch is: in words, and as a bar with one piece per client.
fn overview(clients: &[&Row], progress: &Progress, held: usize) -> El {
    let t = theme();
    let headline = progress.headline(held);
    let counts: Vec<(Phase, String)> = progress
        .parts()
        .map(|(phase, count)| (phase, format!("{count} {}", phase.words())))
        .collect();
    let spoken: Vec<&str> = counts.iter().map(|(_, words)| words.as_str()).collect();
    let spoken = format!("{headline}: {}", spoken.join(", "));
    let bar = row()
        .key("queue-progress")
        .role("progressbar")
        .label("Launch progress")
        .range_value(progress.done() as f64, 0.0, progress.total() as f64)
        .a11y_value(spoken)
        .w_full()
        .h(8.0)
        .gap(3.0)
        .children(
            clients
                .iter()
                .map(|row| mark(Phase::of(&row.view).tone()).grow(1.0).h_full()),
        );
    col()
        .w_full()
        .gap(t.space.sm)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_end()
                .gap(t.space.lg)
                .child(
                    text(headline)
                        .key("queue-headline")
                        .live_region(LiveRegion::Polite)
                        .font(t.ty.figure)
                        .color(t.c.text_primary),
                )
                .child(
                    row()
                        .shrink()
                        .min_w(0.0)
                        .flex_wrap()
                        .justify_end()
                        .gap(t.space.md)
                        .children(counts.into_iter().map(|(phase, words)| {
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(mark(phase.tone()).size(8.0, 8.0))
                                .child(
                                    text(words)
                                        .font(t.ty.small_number)
                                        .color(t.c.text_secondary),
                                )
                        })),
                ),
        )
        .child(bar)
}

fn stage_names(stage: f32) -> El {
    let t = theme();
    let name = |words: &'static str| text(words).font(t.ty.small).color(t.c.text_muted);
    row()
        .w_full()
        .h(28.0)
        .center_y()
        .justify_between()
        .a11y_hidden()
        .child(name("Client"))
        .child(
            row().children(
                STAGES
                    .iter()
                    .map(|words| name(words).w(stage).align(Align::Center)),
            ),
        )
}

fn client(s: &Ui, client: &Row, stage: f32) -> El {
    let t = theme();
    let view = &client.view;
    col()
        .key(format!("queued-{}", view.id))
        .role("listitem")
        .w_full()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.c.border_subtle)
        .transition(motion::fade())
        .child(
            row()
                .w_full()
                .h(ROW_HEIGHT)
                .center_y()
                .gap(t.space.md)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(view.label.as_str())
                                .font(t.ty.label)
                                .color(t.c.text_primary)
                                // Only as wide as the name, or an Arabic one goes to the far end.
                                .self_start()
                                .max_w_full()
                                .truncate()
                                .help_when_truncated(view.label.as_str()),
                        )
                        .child(
                            text(client.place.as_str())
                                .font(t.ty.small)
                                .color(t.c.text_secondary)
                                .truncate()
                                .help_when_truncated(client.place.as_str()),
                        ),
                )
                .child(track(&view.state, stage)),
        )
        .children(trouble(s, view))
}

/// The way from the queue to a result, with the current stage spelled out where the client is.
fn track(state: &InstanceState, stage: f32) -> El {
    let t = theme();
    let at = match state {
        InstanceState::Queued => 0,
        InstanceState::PreparingLock => 1,
        InstanceState::Spawning => 2,
        InstanceState::Idle
        | InstanceState::Running
        | InstanceState::Stopping
        | InstanceState::Exited(_)
        | InstanceState::Failed(_) => RESULT,
    };
    // Nothing says how far a failed or cancelled launch came, so it doesn't claim any stage.
    let passed = match state {
        InstanceState::Idle | InstanceState::Failed(_) => 0,
        _ => at,
    };
    let tone = Tone::from(state);
    let middle = ROW_HEIGHT / 2.0;
    let line = |stages: usize| {
        el().absolute(stage / 2.0, middle - 1.0)
            .size(stage * stages as f32, 2.0)
            .a11y_hidden()
    };
    el().size(stage * STAGES.len() as f32, ROW_HEIGHT)
        // What is inside a growth row moves at once otherwise.
        .animate_layout()
        .motion(SPRING_LAYOUT)
        .child(line(RESULT).fill(t.c.border_subtle))
        .child(line(passed).key("way").fill(tone.hue()))
        .children((0..STAGES.len()).filter(|i| *i != at).map(|i| {
            mark((i < passed).then_some(tone))
                .key(STAGES[i])
                .size(8.0, 8.0)
                .absolute(stage * (i as f32 + 0.5) - 4.0, middle - 4.0)
        }))
        .child(
            row()
                .key("now")
                .absolute(stage * at as f32, 0.0)
                .size(stage, ROW_HEIGHT)
                .center()
                // The badge is translucent, and the line would run through it.
                .child(
                    row()
                        .radius(t.radius.round)
                        .fill(t.c.bg_surface)
                        .child(badge::state_badge(state)),
                ),
        )
}

/// What went wrong with a client and what can be done about it.
fn trouble(s: &Ui, client: &InstanceView) -> Option<El> {
    let t = theme();
    let retry = client
        .retry
        .map(|retry| format!(". Starts again soon, try {} of {}", retry.attempt, retry.of));
    let (what, error) = match &client.state {
        InstanceState::Failed(error) => (error.summary.clone(), Some(error)),
        InstanceState::Exited(exit) if exit.crashed() || retry.is_some() => (exit.describe(), None),
        _ => return None,
    };
    let details = error.map(|error| {
        let error = error.clone();
        Button::new("Details")
            .key(format!("details-{}", client.id))
            .small()
            .quiet()
            .on_press(move |s, _| s.modal = Some(Modal::Error(error.clone())))
    });
    let recovery = first_step(s, client).unwrap_or(Recovery::Relaunch(client.id));
    let recovery = Button::new(recovery_label(recovery))
        .key(format!("recover-{}", client.id))
        .icon(&icons::RESTART)
        .small()
        .on_press(move |s, tx| s.recover(recovery, tx));
    Some(
        row()
            .w_full()
            .min_h(28.0)
            .pb(t.space.sm)
            .gap(t.space.sm)
            .center_y()
            .child(
                icon(&icons::ERROR, 14.0)
                    .color(Tone::Failed.text())
                    .a11y_hidden(),
            )
            .child(
                text(format!("{what}{}", retry.unwrap_or_default()))
                    .font(t.ty.small)
                    .color(Tone::Failed.text())
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
            )
            .children(details)
            .child(recovery),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, sent, settle, shows};
    use crate::backend::{LockStatus, Snapshot, UiCommand, UiEvent};
    use crate::instance::InstanceId;
    use crate::scenes;
    use rune::Runtime;

    #[test]
    fn clients_move_along_the_track_as_they_start() {
        let (rt, _end) = open(WIDE, scenes::queue_retrying);
        let at = |id: InstanceId| {
            let client = format!("queued-{id}");
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("now") && e.path.contains(&client))
                .unwrap()
                .rect[0]
        };
        let (queued, starting, running, failed) = (at(4), at(3), at(1), at(2));
        assert!(
            queued < starting && starting < running,
            "{queued} {starting} {running}"
        );
        assert_eq!(running, failed);
    }

    #[test]
    fn a_name_takes_only_the_room_it_needs() {
        const NAME: &str = "حساب التداول";
        let (rt, _end) = open(WIDE, |s| {
            scenes::queue_held(s);
            let mut clients: Vec<_> = s.rows.all().iter().map(|row| row.view.clone()).collect();
            clients[0].label = NAME.into();
            s.rows.set(clients);
        });
        let all = rt.elements();
        let name = all.iter().find(|e| e.text.as_deref() == Some(NAME));
        let width = name.expect("the client waits").rect[2];
        assert!(width < 120.0, "{width}");
    }

    #[test]
    fn a_client_slides_to_its_next_stage_when_the_worker_reports_it() {
        let (mut rt, end) = open(WIDE, scenes::queue_held);
        let mut client = None;
        rt.update(|s, _| client = s.rows.get(1).map(|row| row.view.clone()));
        let mut client = client.unwrap();
        let mut report = |rt: &mut Runtime<Ui>, state, frames| {
            client.state = state;
            let snapshot = Snapshot {
                instances: vec![client.clone()],
                lock: LockStatus::Released,
                watching: true,
                batch: vec![client.id],
                held: 0,
            };
            end.events
                .send(UiEvent::Snapshot(Box::new(snapshot)))
                .unwrap();
            for _ in 0..frames {
                rt.frame(1.0 / 60.0);
            }
            rt.presented("now").unwrap().0[0]
        };
        let queued = report(&mut rt, InstanceState::Queued, 60);
        let on_its_way = report(&mut rt, InstanceState::Spawning, 5);
        let starting = report(&mut rt, InstanceState::Spawning, 60);
        assert!(
            queued + 1.0 < on_its_way && on_its_way < starting - 1.0,
            "{queued} {on_its_way} {starting}"
        );

        rt.update(|s, _| s.config.interface.reduce_motion = true);
        assert_eq!(report(&mut rt, InstanceState::Queued, 1), queued);
    }

    #[test]
    fn a_held_queue_can_be_started_or_cancelled() {
        let (mut rt, end) = open(WIDE, scenes::queue_held);
        click(&mut rt, "start-queue");
        click(&mut rt, "cancel-queue");
        assert_eq!(sent(&end), [UiCommand::StartQueue, UiCommand::CancelQueue]);
    }

    #[test]
    fn cancel_is_blocked_once_nothing_waits() {
        let (mut rt, end) = open(WIDE, scenes::queue_finished);
        assert!(!shows(&rt, "start-queue"));
        click(&mut rt, "cancel-queue");
        assert_eq!(sent(&end), []);

        // What is starting already can't be cancelled either.
        rt.update(|s, _| s.batch.truncate(1));
        settle(&mut rt);
        assert!(cancel_is_disabled(&rt));
        let (rt, _end) = open(WIDE, scenes::queue_retrying);
        assert!(!cancel_is_disabled(&rt));
    }

    fn cancel_is_disabled(rt: &Runtime<Ui>) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("cancel-queue") && e.disabled)
    }

    #[test]
    fn a_failed_client_shows_its_error_and_can_be_launched_again() {
        let (mut rt, end) = open(WIDE, scenes::queue_finished);
        click(&mut rt, "recover-2");
        click(&mut rt, "recover-4");
        assert_eq!(
            sent(&end),
            [UiCommand::Restart(vec![2]), UiCommand::Restart(vec![4])]
        );
        // The crashed one has no error behind it.
        assert!(!shows(&rt, "details-4"));
        click(&mut rt, "details-2");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::Error(_)))));
    }

    #[test]
    fn an_empty_queue_leads_to_the_launch_dialog() {
        let (mut rt, _end) = open(WIDE, scenes::queue_empty);
        assert!(!shows(&rt, "cancel-queue"));
        click(&mut rt, "queue-launch");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::Launch(_)))));
    }
}
