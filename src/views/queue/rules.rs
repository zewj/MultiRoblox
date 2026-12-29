//! How clients are started, stopped and started again.

use crate::components::{form, icons, panel};
use crate::config::{
    MAX_BACKOFF, MAX_CONCURRENT, MAX_RETRIES, MAX_STAGGER_MS, MAX_STOP_TIMEOUT_MS, Rules,
};
use crate::state::Ui;
use crate::theme::theme;
use rune::El;
use rune_kit::{NumberField, NumberFieldState};
use std::time::Duration;

/// What is typed into the number fields, which may not be a valid rule yet.
pub struct RulesForm {
    stagger_ms: NumberFieldState,
    max_concurrent: NumberFieldState,
    stop_timeout_ms: NumberFieldState,
    max_retries: NumberFieldState,
    backoff: NumberFieldState,
}

impl From<&Rules> for RulesForm {
    fn from(rules: &Rules) -> Self {
        let restart = &rules.auto_restart;
        // 1.1 as an `f32` is 1.100000023841858 as an `f64`.
        let backoff = (f64::from(restart.backoff) * 10.0).round() / 10.0;
        Self {
            stagger_ms: NumberFieldState::new(Some(rules.stagger_ms as f64)),
            max_concurrent: NumberFieldState::new(Some(f64::from(rules.max_concurrent))),
            stop_timeout_ms: NumberFieldState::new(Some(rules.stop_timeout_ms as f64)),
            max_retries: NumberFieldState::new(Some(f64::from(restart.max_retries))),
            backoff: NumberFieldState::new(Some(backoff)),
        }
    }
}

/// A rule that is a number. `save` runs once a value is settled, and always gets one in range.
fn rule(
    key: &'static str,
    label: &str,
    detail: &str,
    field: NumberField,
    edit: fn(&mut RulesForm) -> &mut NumberFieldState,
    save: fn(&mut Rules, f64),
) -> El {
    let field = field
        .label(label)
        .description(detail)
        .stepper(true)
        .allow_empty(false)
        .width(Some(140.0))
        // Any lower and the stepper's buttons shrink below 24 points.
        .height(32.0)
        .on_edit(move |s: &mut Ui| edit(&mut s.rules))
        .on_commit_tx(move |s: &mut Ui, value, tx| {
            if let Some(value) = value {
                s.change(|config| save(&mut config.rules, value), tx);
            }
        })
        .build(&theme().kit)
        .key(key);
    form::setting(label, detail, field)
}

pub fn launching(s: &Ui) -> El {
    panel::card(
        "Starting and stopping",
        None,
        vec![
            rule(
                "stagger",
                "Stagger delay",
                &format!(
                    "How long the next launch waits after one has started. 0 to {MAX_STAGGER_MS} ms."
                ),
                NumberField::new(&s.rules.stagger_ms)
                    .range(0.0..=MAX_STAGGER_MS as f64)
                    .integer()
                    .step(500.0)
                    .suffix("ms"),
                |form| &mut form.stagger_ms,
                |rules, value| rules.stagger_ms = value as u64,
            ),
            rule(
                "concurrent",
                "Max concurrent launches",
                &format!(
                    "How many clients may be starting at once. The rest wait their turn. \
                     1 to {MAX_CONCURRENT}."
                ),
                NumberField::new(&s.rules.max_concurrent)
                    .range(1.0..=f64::from(MAX_CONCURRENT))
                    .integer(),
                |form| &mut form.max_concurrent,
                |rules, value| rules.max_concurrent = value as u32,
            ),
            rule(
                "stop-timeout",
                "Graceful stop timeout",
                &format!(
                    "How long Terminate waits for a client to close before it ends it by force. \
                     0 to {MAX_STOP_TIMEOUT_MS} ms."
                ),
                NumberField::new(&s.rules.stop_timeout_ms)
                    .range(0.0..=MAX_STOP_TIMEOUT_MS as f64)
                    .integer()
                    .step(1000.0)
                    .suffix("ms"),
                |form| &mut form.stop_timeout_ms,
                |rules, value| rules.stop_timeout_ms = value as u64,
            ),
        ],
    )
}

pub fn auto_restart(s: &Ui) -> El {
    const BLOCKED: &str = "To change these, turn on \"Restart crashed clients\" first.";
    let rules = &s.config.rules;
    let on = rules.auto_restart.enabled;
    let numbers = [
        rule(
            "retries",
            "Max retries",
            &format!("How many times in a row one client is started again. 1 to {MAX_RETRIES}."),
            NumberField::new(&s.rules.max_retries)
                .range(1.0..=f64::from(MAX_RETRIES))
                .integer()
                .disabled(!on),
            |form| &mut form.max_retries,
            |rules, value| rules.auto_restart.max_retries = value as u32,
        ),
        rule(
            "backoff",
            "Backoff multiplier",
            &format!(
                "The first wait is the stagger delay, at least 1 s. Each one after it is \
                 this many times longer. 1 to {MAX_BACKOFF}."
            ),
            NumberField::new(&s.rules.backoff)
                .range(1.0..=f64::from(MAX_BACKOFF))
                .decimals(1)
                .step(0.5)
                .prefix("×")
                .disabled(!on),
            |form| &mut form.backoff,
            |rules, value| rules.auto_restart.backoff = value as f32,
        ),
    ];
    let numbers = numbers.map(|rule| if on { rule } else { rule.help(BLOCKED) });
    let toggle = form::toggle(
        "auto-restart",
        "Restart crashed clients",
        "Starts a client again if it crashes or never opens a window. Only for clients launched \
         from MultiRoblox.",
        on,
        None,
        |s, on, tx| s.change(|config| config.rules.auto_restart.enabled = on, tx),
    );
    let effect = if on { &effect(rules) } else { BLOCKED };
    let mut body = vec![toggle];
    body.extend(numbers);
    body.push(form::note(&icons::CLOCK, effect));
    body.push(form::note(
        &icons::INFO,
        "Roblox doesn't say what its exit codes mean, so a normal close with a code other than 0 \
         can count as a crash.",
    ));
    panel::card("Auto-restart", None, body)
}

fn effect(rules: &Rules) -> String {
    let restart = &rules.auto_restart;
    let stagger = Duration::from_millis(rules.stagger_ms);
    let waits: Vec<String> = (0..restart.max_retries)
        .map(|retries| seconds(restart.wait(stagger, retries).as_secs_f64()))
        .collect();
    match waits.as_slice() {
        [] => String::new(),
        [first, .., last] if first != last && waits.len() > 4 => {
            format!("Waits {} and so on, up to {last}.", waits[..3].join(", "))
        }
        [start @ .., last] if start.first().is_some_and(|first| first != last) => {
            format!("Waits {}, then {last}.", start.join(", "))
        }
        [first, ..] => format!("Waits {first} before every try."),
    }
}

/// "2 s", "4.5 s", "2 min 8 s".
fn seconds(wait: f64) -> String {
    if wait < 60.0 {
        return format!("{} s", (wait * 10.0).round() / 10.0);
    }
    let whole = wait.round() as u64;
    match (whole / 60, whole % 60) {
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{click, open, press, rect, sent};
    use crate::backend::UiCommand;
    use crate::config::AutoRestart;
    use crate::scenes;
    use crate::worker::WorkerEnd;
    use rune::{Key, Runtime};

    /// Tall enough for the whole page.
    const TALL: (f32, f32) = (1180.0, 1400.0);

    fn enter(rt: &mut Runtime<Ui>, key: &str, digits: &str) {
        let [x, y, _, h] = rect(rt, key);
        let (x, y) = (x + 20.0, y + h / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        press(rt, Key::Command('a'));
        for digit in digits.chars() {
            press(rt, Key::Text(digit.to_string()));
        }
        press(rt, Key::Enter);
    }

    /// The rules of the only settings that were sent.
    fn saved(end: &WorkerEnd) -> Rules {
        match sent(end).as_slice() {
            [UiCommand::Configure(config)] => config.rules.clone(),
            other => panic!("expected one change, got {other:?}"),
        }
    }

    fn with_auto_restart(s: &mut Ui) {
        s.config.rules.auto_restart.enabled = true;
        scenes::queue_empty(s);
    }

    #[test]
    fn every_number_is_saved_and_kept_within_its_limits() {
        let (mut rt, end) = open(TALL, with_auto_restart);
        type Read = fn(&Rules) -> f64;
        let rules: [(&str, Read, &str, f64, f64, f64); 5] = [
            (
                "stagger",
                |r| r.stagger_ms as f64,
                "750",
                750.0,
                0.0,
                20_000.0,
            ),
            (
                "concurrent",
                |r| r.max_concurrent.into(),
                "2",
                2.0,
                1.0,
                10.0,
            ),
            (
                "stop-timeout",
                |r| r.stop_timeout_ms as f64,
                "9000",
                9000.0,
                0.0,
                60_000.0,
            ),
            (
                "retries",
                |r| r.auto_restart.max_retries.into(),
                "5",
                5.0,
                1.0,
                10.0,
            ),
            (
                "backoff",
                |r| r.auto_restart.backoff.into(),
                "2.5",
                2.5,
                1.0,
                5.0,
            ),
        ];
        for (key, read, typed, value, min, max) in rules {
            enter(&mut rt, key, typed);
            assert_eq!(read(&saved(&end)), value, "{key}");
            enter(&mut rt, key, "999999");
            assert_eq!(read(&saved(&end)), max, "{key} over its limit");
            enter(&mut rt, key, "0");
            assert_eq!(read(&saved(&end)), min, "{key} under its limit");
        }
    }

    #[test]
    fn arrow_keys_step_a_number() {
        let (mut rt, end) = open(TALL, scenes::queue_empty);
        enter(&mut rt, "stagger", "2000");
        sent(&end);
        press(&mut rt, Key::Up);
        assert_eq!(saved(&end).stagger_ms, 2500);
    }

    #[test]
    fn retry_rules_are_only_open_while_auto_restart_is_on() {
        let (mut rt, end) = open(TALL, scenes::queue_empty);
        enter(&mut rt, "retries", "7");
        enter(&mut rt, "backoff", "3");
        assert_eq!(sent(&end), []);
        click(&mut rt, "auto-restart");
        assert!(saved(&end).auto_restart.enabled);
        enter(&mut rt, "retries", "7");
        assert_eq!(saved(&end).auto_restart.max_retries, 7);
    }

    #[test]
    fn the_effect_of_backoff_is_told_in_words() {
        let words = |stagger_ms, max_retries, backoff| {
            effect(&Rules {
                stagger_ms,
                auto_restart: AutoRestart {
                    enabled: true,
                    max_retries,
                    backoff,
                },
                ..Rules::default()
            })
        };
        assert_eq!(words(2000, 3, 2.0), "Waits 2 s, 4 s, then 8 s.");
        assert_eq!(words(0, 2, 1.5), "Waits 1 s, then 1.5 s.");
        assert_eq!(words(3000, 1, 2.0), "Waits 3 s before every try.");
        assert_eq!(words(3000, 10, 1.0), "Waits 3 s before every try.");
        assert_eq!(
            words(2000, 10, 2.0),
            "Waits 2 s, 4 s, 8 s and so on, up to 5 min."
        );
        assert_eq!(
            words(20_000, 4, 2.0),
            "Waits 20 s, 40 s, 1 min 20 s, then 2 min 40 s."
        );
    }

    #[test]
    fn a_saved_multiplier_shows_no_rounding_noise() {
        let mut rules = Rules::default();
        rules.auto_restart.backoff = 1.1;
        assert_eq!(RulesForm::from(&rules).backoff.text(), "1.1");
    }
}
