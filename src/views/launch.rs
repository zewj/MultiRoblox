//! Choosing what to open, in how many windows and how far apart.

use super::Room;
use crate::backend::{LaunchOrder, Notice, Target};
use crate::components::modal::{Dialog, aside};
use crate::components::{Button, form, icons};
use crate::config::{Config, Game, MAX_STAGGER_MS, MAX_WINDOWS, Profile, ProfileId};
use crate::instance::InstanceState;
use crate::redact;
use crate::state::{Modal, Ui, order_for};
use crate::theme::theme;
use crate::util;
use crate::views::profile_editor::ProfileForm;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use rune_kit::{NumberField, NumberFieldState, Select, SelectAppearance, SelectOption, TextInput};

const PROFILE: &str = "launch-profile";
const LINK: &str = "launch-link";
const GO: &str = "launch-go";
const LINK_HINT: &str = "A number, or a link from roblox.com/games.";
/// Tall enough for a number field's stepper buttons to be easy to hit.
const FIELD_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Home,
    Profile,
    Game,
}

impl What {
    fn label(self) -> &'static str {
        match self {
            What::Home => "Roblox home",
            What::Profile => "Saved profile",
            What::Game => "Game",
        }
    }
}

struct Numbers {
    windows: NumberFieldState,
    delay: NumberFieldState,
    tile: bool,
}

impl Numbers {
    fn new(windows: u32, delay_ms: u64, tile: bool) -> Self {
        Self {
            windows: NumberFieldState::new(Some(windows.into())),
            delay: NumberFieldState::new(Some(delay_ms as f64)),
            tile,
        }
    }

    fn of(profile: &Profile, config: &Config) -> Self {
        let delay = profile.stagger_ms.unwrap_or(config.rules.stagger_ms);
        Self::new(profile.windows, delay, profile.tile)
    }

    /// How many windows and the delay between them, or what is wrong with what was typed.
    fn read(&self) -> Result<(u32, u64), String> {
        let value = |field: &NumberFieldState| field.value().filter(|_| !field.is_invalid());
        let windows =
            value(&self.windows).ok_or_else(|| format!("Choose 1 to {MAX_WINDOWS} windows"))?;
        let delay = value(&self.delay)
            .ok_or_else(|| format!("Choose a delay of 0 to {MAX_STAGGER_MS} ms"))?;
        Ok((windows as u32, delay as u64))
    }
}

pub struct LaunchForm {
    what: What,
    numbers: Numbers,
    /// The chosen profile, and its own numbers with any changes made here.
    profile: Option<(ProfileId, Numbers)>,
    link: TextEdit,
    /// Why the last link wasn't taken. Gone as soon as the link changes.
    refused: Option<String>,
    /// A recent place, used instead of the typed link.
    picked: Option<Game>,
}

impl LaunchForm {
    pub fn new(config: &Config) -> Self {
        let first = config.profiles.first();
        Self {
            what: What::Home,
            numbers: Numbers::new(
                config.interface.launch_count,
                config.rules.stagger_ms,
                false,
            ),
            profile: first.map(|profile| (profile.id, Numbers::of(profile, config))),
            link: TextEdit::default(),
            refused: None,
            picked: None,
        }
    }

    fn numbers(&self) -> &Numbers {
        match (self.what, &self.profile) {
            (What::Profile, Some((_, numbers))) => numbers,
            _ => &self.numbers,
        }
    }

    fn numbers_mut(&mut self) -> &mut Numbers {
        match (self.what, &mut self.profile) {
            (What::Profile, Some((_, numbers))) => numbers,
            _ => &mut self.numbers,
        }
    }

    fn game(&self, config: &Config) -> Result<Game, String> {
        if let Some(game) = &self.picked {
            return Ok(game.clone());
        }
        let link = util::parse_link(&self.link.text)?;
        let known = config.recent.iter().find(|known| known.link == link);
        Ok(known.cloned().unwrap_or_else(|| Game {
            name: String::new(),
            link,
        }))
    }

    /// The choices as the profile they amount to, or what is still missing.
    fn as_profile(&self, config: &Config) -> Result<Profile, String> {
        let base = match self.what {
            What::Home => Profile {
                alias: Target::Home.describe(),
                ..Profile::default()
            },
            What::Profile => self
                .profile
                .as_ref()
                .and_then(|(id, _)| config.profile(*id))
                .cloned()
                .ok_or("Choose a profile")?,
            What::Game => {
                let game = self.game(config)?;
                Profile {
                    alias: name_of(&game),
                    link: Some(game.link),
                    ..Profile::default()
                }
            }
        };
        let (windows, delay) = self.numbers().read()?;
        Ok(Profile {
            windows,
            stagger_ms: Some(delay),
            tile: self.numbers().tile,
            ..base
        })
    }

    fn order(&self, s: &Ui, hold: bool) -> Result<(Profile, LaunchOrder), String> {
        let profile = self.as_profile(&s.config)?;
        let mut order = order_for(&profile, hold)?;
        order.tile &= s.features().tiling;
        if self.what != What::Profile {
            // The worker numbers clients that have no name of their own.
            for plan in &mut order.plans {
                plan.label = None;
            }
        }
        Ok((profile, order))
    }

    fn link_changed(&mut self) {
        self.refused = redact::login_secret(&self.link.text).map(str::to_owned);
        if self.refused.is_some() {
            // Anyone who sees it can sign in with it, so it doesn't stay on screen.
            self.link.clear();
        }
    }
}

fn name_of(game: &Game) -> String {
    if game.name.trim().is_empty() {
        Target::Link(game.link.clone()).describe()
    } else {
        game.name.clone()
    }
}

fn open_form(s: &mut Ui) -> Option<&mut LaunchForm> {
    match &mut s.modal {
        Some(Modal::Launch(form)) => Some(form),
        _ => None,
    }
}

/// Launches, or with `hold` adds to the queue. Returns whether nothing was missing.
fn start(s: &mut Ui, hold: bool, tx: &mut Tx) -> bool {
    let Some(Modal::Launch(form)) = &s.modal else {
        return false;
    };
    let saved = form.what == What::Profile;
    let (profile, order) = match form.order(s, hold) {
        Ok(ready) => ready,
        Err(why) => {
            if let Some(form) = open_form(s) {
                form.refused = Some(why);
            }
            return false;
        }
    };
    s.modal = None;
    if !saved {
        s.change(
            |config| {
                config.interface.launch_count = profile.windows;
                if let Some(link) = profile.link {
                    config.remember(Game {
                        name: profile.alias,
                        link,
                    });
                }
            },
            tx,
        );
    }
    let windows = util::count(order.plans.len(), "window");
    s.launch(order, tx);
    if hold {
        let words = format!("Added {windows} to the queue");
        s.toasts.push(Notice::Done(words), tx.clock());
    }
    true
}

fn save_as_profile(s: &mut Ui) {
    let Some(Modal::Launch(form)) = &s.modal else {
        return;
    };
    if let Ok(mut profile) = form.as_profile(&s.config) {
        // Left alone, the delay keeps following the rules.
        if profile.stagger_ms == Some(s.config.rules.stagger_ms) {
            profile.stagger_ms = None;
        }
        s.modal = Some(Modal::EditProfile(Box::new(ProfileForm::new(profile))));
    }
}

/// What "Launch" does, in words.
fn outlook(windows: u32, delay_ms: u64, waiting: usize) -> String {
    let many = util::count(windows as usize, "window");
    let seconds = |ms: u64| ms as f64 / 1000.0;
    let after = |ms: u64| match seconds(ms).round() {
        s if s < 1.0 => String::new(),
        s if s < 90.0 => format!(", the last after about {s} s"),
        s => format!(", the last after about {} min", (s / 60.0).round()),
    };
    let every = seconds(delay_ms);
    match (windows, delay_ms, waiting) {
        (1, _, 0) => format!("{many}, right away."),
        (1, _, _) => format!("{many}, after the {waiting} already waiting."),
        (_, 0, 0) => format!("{many}, one right after the other."),
        (_, 0, _) => format!("{many}, after the {waiting} already waiting."),
        (2, _, 0) => format!("{many}, {every} s apart."),
        (_, _, 0) => {
            let last = after(u64::from(windows - 1) * delay_ms);
            format!("{many}, one every {every} s{last}.")
        }
        _ => format!("{many}, one every {every} s, after the {waiting} already waiting."),
    }
}

fn profile_field(s: &Ui, form: &LaunchForm, layer: &mut Vec<El>) -> El {
    let chosen = form
        .profile
        .as_ref()
        .and_then(|(id, _)| s.config.profile(*id));
    let options = s
        .config
        .profiles
        .iter()
        .map(|profile| SelectOption::new(profile.id.to_string(), profile.alias.as_str()));
    let current = chosen.map(|profile| profile.id.to_string());
    let select = Select::options(PROFILE, options)
        .label("Profile")
        .current(current.as_deref())
        .appearance(SelectAppearance::Field)
        .fill()
        .press_on_return(true)
        .open(s.open_menu == Some(PROFILE))
        .on_toggle(|s: &mut Ui| {
            s.open_menu = (s.open_menu != Some(PROFILE)).then_some(PROFILE);
        })
        .on_close(|s: &mut Ui| {
            if s.open_menu == Some(PROFILE) {
                s.open_menu = None;
            }
        })
        .on_choose(|s: &mut Ui, id: &str, _: &mut Tx| {
            s.open_menu = None;
            let found = id.parse().ok().and_then(|id| s.config.profile(id));
            let chosen = found.map(|profile| (profile.id, Numbers::of(profile, &s.config)));
            if let Some(form) = open_form(s) {
                form.profile = chosen;
            }
        })
        .build(&theme().kit, layer)
        .h(FIELD_HEIGHT);
    let place = chosen.map_or_else(String::new, |profile| {
        let link = profile.link.clone();
        link.map_or(Target::Home, Target::Link).describe()
    });
    let problem = form.order(s, false).err();
    form::field("Profile", &place, problem.as_deref(), select)
}

fn link_field(form: &LaunchForm) -> El {
    let typed = form.link.text.trim();
    let (hint, error) = match (util::parse_link(typed), &form.refused) {
        (Ok(link), _) => (Target::Link(link).describe(), None),
        (Err(_), Some(why)) => (String::new(), Some(why.clone())),
        // Someone who is still typing isn't wrong yet.
        (Err(why), None) if !typed.is_empty() && !form.link.focused => (String::new(), Some(why)),
        (Err(_), None) => (LINK_HINT.to_owned(), None),
    };
    let about = error.as_deref().unwrap_or(&hint);
    let input = TextInput::new(&form.link)
        .label("Place ID or game link")
        .description(about)
        .placeholder("For example 920587237")
        .height(FIELD_HEIGHT)
        .width(None)
        .invalid(error.is_some())
        .on_edit_opt(|s: &mut Ui| Some(&mut open_form(s)?.link))
        .on_change(|s: &mut Ui, _: &mut Tx| {
            if let Some(form) = open_form(s) {
                form.link_changed();
            }
        })
        .on_submit(|s: &mut Ui, tx: &mut Tx| {
            start(s, false, tx);
        })
        .build(&theme().kit)
        .key(LINK);
    form::field("Place ID or game link", &hint, error.as_deref(), input)
}

/// Stands where the link field was. The link itself may hold a server code, so only its name shows.
fn picked_field(game: &Game) -> El {
    let t = theme();
    let place = Target::Link(game.link.clone()).describe();
    let name = name_of(game);
    let place = (place != name).then(|| {
        text(place)
            .font(t.ty.small)
            .color(t.c.text_secondary)
            .shrink()
            .truncate()
    });
    let token = row()
        .key("launch-picked")
        .w_full()
        .h(FIELD_HEIGHT)
        .pl(t.space.sm)
        .gap(t.space.sm)
        .center_y()
        .radius(t.radius.control)
        .fill(t.c.bg_elevated)
        .outline(1.0, 0.0, t.c.border_control)
        .child(
            text(name)
                .font(t.ty.label)
                .color(t.c.text_primary)
                .shrink()
                .truncate(),
        )
        .children(place)
        .child(el().grow(1.0))
        .child(
            Button::new("Choose another game")
                .key("launch-unpick")
                .icon(&icons::CLOSE)
                .icon_only(true)
                .quiet()
                .small()
                .on_press(|s, tx| {
                    if let Some(form) = open_form(s) {
                        form.picked = None;
                        tx.focus(LINK, false);
                    }
                }),
        );
    form::field("Game", "", None, token)
}

/// Long names would push a chip out of the dialog.
fn shortened(name: &str) -> String {
    const LONGEST: usize = 36;
    match name.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.to_owned(),
    }
}

fn recent_places(recent: &[Game]) -> El {
    let t = theme();
    let chips = recent.iter().enumerate().map(|(i, game)| {
        let place = Target::Link(game.link.clone()).describe();
        let game = game.clone();
        Button::new(shortened(&name_of(&game)))
            .key(format!("launch-recent-{i}"))
            .small()
            .help(place)
            .on_press(move |s, tx| {
                if let Some(form) = open_form(s) {
                    form.picked = Some(game.clone());
                    tx.focus(GO, false);
                }
            })
    });
    let chips = row().w_full().flex_wrap().gap(t.space.xs).children(chips);
    form::field("Recent places", "", None, chips)
}

/// What goes with the kind that is chosen.
fn source(s: &Ui, form: &LaunchForm, layer: &mut Vec<El>) -> El {
    let t = theme();
    let part = |key: &'static str| col().key(key).w_full().gap(t.space.md);
    match (form.what, &form.picked) {
        (What::Home, _) => part("launch-home").child(
            text("Every window opens the Roblox home screen, where you pick a game.")
                .font(t.ty.small)
                .color(t.c.text_secondary)
                .wrap(),
        ),
        (What::Profile, _) => part("launch-saved").child(profile_field(s, form, layer)),
        (What::Game, Some(game)) => part("launch-known").child(picked_field(game)),
        (What::Game, None) => {
            let recent = &s.config.recent;
            part("launch-typed")
                .child(link_field(form))
                .children((!recent.is_empty()).then(|| recent_places(recent)))
        }
    }
}

fn kinds(form: &LaunchForm) -> El {
    let kinds: Vec<What> = [What::Home, What::Profile, What::Game]
        .into_iter()
        .filter(|what| *what != What::Profile || form.profile.is_some())
        .collect();
    let labels: Vec<form::Choice> = kinds
        .iter()
        .map(|what| form::Choice::new(what.label()))
        .collect();
    let chosen = kinds.iter().position(|what| *what == form.what);
    let control = form::choices(
        "launch-what",
        "What to open",
        &labels,
        chosen.unwrap_or(0),
        move |s, i, _| {
            if let (Some(form), Some(what)) = (open_form(s), kinds.get(i)) {
                form.what = *what;
                form.refused = None;
            }
        },
    );
    form::field("What to open", "", None, control)
}

/// Enter in a number field settles its value. When everything is in place it launches as well.
fn on_enter(s: &mut Ui, key: &KeyEvent, tx: &mut Tx) -> bool {
    key.key == Key::Enter && start(s, false, tx)
}

fn numbers(numbers: &Numbers) -> El {
    let t = theme();
    let windows = NumberField::new(&numbers.windows)
        .label("Windows")
        .range(1.0..=f64::from(MAX_WINDOWS))
        .integer()
        .height(FIELD_HEIGHT)
        .stepper(true)
        .allow_empty(false)
        .autofocus()
        .select_all_on_focus(true)
        .on_edit_opt(|s: &mut Ui| Some(&mut open_form(s)?.numbers_mut().windows))
        .on_key(on_enter)
        .build(&t.kit)
        .w_full()
        .key("launch-count");
    let delay = NumberField::new(&numbers.delay)
        .label("Delay between windows")
        .range(0.0..=MAX_STAGGER_MS as f64)
        .integer()
        .step(250.0)
        .height(FIELD_HEIGHT)
        .stepper(true)
        .allow_empty(false)
        .suffix("ms")
        .on_edit_opt(|s: &mut Ui| Some(&mut open_form(s)?.numbers_mut().delay))
        .on_key(on_enter)
        .build(&t.kit)
        .w_full()
        .key("launch-delay");
    row()
        .w_full()
        .equal_columns(2)
        .gap(t.space.lg)
        .child(form::field("Windows", "", None, windows))
        .child(form::field("Delay between windows", "", None, delay))
}

pub fn view(s: &Ui, form: &LaunchForm, room: Room, layer: &mut Vec<El>) -> El {
    let ready = form.order(s, false);
    let why = ready.as_ref().err().map(String::as_str);
    let layout = s.config.rules.tile_layout.label();
    let tile = form::toggle(
        "launch-tile",
        "Arrange windows when done",
        &format!("{layout} layout, once all of them are open."),
        form.numbers().tile,
        (!s.features().tiling).then_some("MultiRoblox can't arrange windows on this system."),
        |s, on, _| {
            if let Some(form) = open_form(s) {
                form.numbers_mut().tile = on;
            }
        },
    );
    let queued = |row: &&crate::rows::Row| row.view.state == InstanceState::Queued;
    let waiting = s.rows.all().iter().filter(queued).count();
    let plan = match form.numbers().read() {
        Ok((windows, delay)) => outlook(windows, delay, waiting.saturating_sub(s.held)),
        Err(why) => format!("{why}."),
    };

    let unsaved = match form.what {
        What::Profile => Some("It is a saved profile already"),
        What::Home | What::Game => why,
    };
    Dialog {
        key: "launch-dialog",
        title: "Launch Roblox".into(),
        width: 520.0,
        body: vec![
            kinds(form),
            source(s, form, layer),
            numbers(form.numbers()),
            tile,
            form::note(&icons::CLOCK, &plan).key("launch-outlook"),
            form::note(
                &icons::INFO,
                "Use a different account in each window. Roblox usually disconnects an account that joins a second game.",
            ),
        ],
        buttons: vec![
            aside(
                Button::new("Save as profile")
                    .key("launch-save")
                    .quiet()
                    .blocked(unsaved)
                    .on_press(|s, _| save_as_profile(s)),
            ),
            Button::new("Cancel")
                .key("launch-cancel")
                .on_press(|s, _| s.modal = None),
            Button::new("Add to queue")
                .key("launch-queue")
                .help("They wait there until you start the queue")
                .blocked(why)
                .on_press(|s, tx| {
                    start(s, true, tx);
                }),
            Button::new("Launch")
                .key(GO)
                .icon(&icons::LAUNCH)
                .primary()
                .blocked(why)
                .on_press(|s, tx| {
                    start(s, false, tx);
                })
                .default_button(),
        ],
    }
    .build((room.width, room.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, misfits, open, press, sent, settle, shows};
    use crate::backend::{Features, LaunchPlan, SystemInfo, UiCommand, UiEvent};
    use crate::components::modal::tests::{blocked, words};
    use crate::scenes;
    use crate::worker::WorkerEnd;
    use rune::Runtime;
    use std::time::Duration;

    fn dialog(setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        open(WIDE, |s| {
            setup(s);
            s.open_launch();
        })
    }

    fn choose(rt: &mut Runtime<Ui>, what: What) {
        rt.click_by_role("radio", what.label());
        settle(rt);
    }

    fn type_text(rt: &mut Runtime<Ui>, words: &str) {
        press(rt, Key::Text(words.into()));
    }

    fn type_link(rt: &mut Runtime<Ui>, words: &str) {
        choose(rt, What::Game);
        click(rt, LINK);
        type_text(rt, words);
    }

    fn plan(label: Option<&str>, link: Option<&str>) -> LaunchPlan {
        LaunchPlan {
            label: label.map(Into::into),
            target: link.map_or(Target::Home, |link| Target::Link(link.into())),
            exe: None,
            args: Vec::new(),
        }
    }

    fn order(plans: Vec<LaunchPlan>, delay_ms: u64) -> LaunchOrder {
        LaunchOrder {
            plans,
            stagger: Some(Duration::from_millis(delay_ms)),
            tile: false,
            hold: false,
        }
    }

    /// The settings and the launch that were sent, in that order and nothing else.
    fn configured_and_launched(end: &WorkerEnd) -> (Config, LaunchOrder) {
        match <[UiCommand; 2]>::try_from(sent(end)) {
            Ok([UiCommand::Configure(config), UiCommand::Launch(order)]) => (*config, order),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn enter_opens_roblox_home_as_often_as_last_time() {
        let (mut rt, end) = dialog(|s| s.config.interface.launch_count = 2);
        press(&mut rt, Key::Enter);
        let (config, launched) = configured_and_launched(&end);
        assert_eq!(launched, order(vec![plan(None, None); 2], 2000));
        assert_eq!(config.interface.launch_count, 2);
        assert!(config.recent.is_empty());
        assert!(rt.state.modal.is_none() && !shows(&rt, "launch-dialog"));
    }

    #[test]
    fn a_number_and_enter_are_enough() {
        let (mut rt, end) = dialog(|_| {});
        type_text(&mut rt, "3");
        press(&mut rt, Key::Enter);
        let (config, launched) = configured_and_launched(&end);
        assert_eq!(launched.plans.len(), 3);
        assert_eq!(config.interface.launch_count, 3);
    }

    #[test]
    fn too_many_windows_become_the_most_before_anything_launches() {
        let (mut rt, end) = dialog(|_| {});
        type_text(&mut rt, "50");
        assert_eq!(blocked(&rt, GO).as_deref(), Some("Choose 1 to 10 windows"));
        press(&mut rt, Key::Enter);
        assert_eq!(sent(&end), []);
        assert!(blocked(&rt, GO).is_none() && words(&rt).contains("10 windows,"));
        press(&mut rt, Key::Enter);
        assert_eq!(configured_and_launched(&end).1.plans.len(), 10);
    }

    #[test]
    fn a_profile_launches_with_its_own_names_and_numbers() {
        let (mut rt, end) = open(WIDE, scenes::launch_dialog);
        choose(&mut rt, What::Profile);
        assert!(words(&rt).contains("4 windows, one every 3.5 s, the last after about 11 s."));
        click(&mut rt, "launch-profile-trigger");
        click(&mut rt, "launch-profile-option-2");
        assert!(rt.state.open_menu.is_none());
        assert!(words(&rt).contains("2 windows, 2 s apart."));
        click(&mut rt, GO);
        let link = Some("roblox://placeId=920587237&linkCode=555");
        let plans = vec![plan(Some("Trading 1"), link), plan(Some("Trading 2"), link)];
        assert_eq!(sent(&end), [UiCommand::Launch(order(plans, 2000))]);
    }

    #[test]
    fn numbers_changed_for_a_profile_stay_with_it() {
        let (mut rt, end) = open(WIDE, scenes::launch_dialog);
        choose(&mut rt, What::Profile);
        rt.focus_by_role("spinbutton", "Windows");
        type_text(&mut rt, "1");
        choose(&mut rt, What::Home);
        assert!(words(&rt).contains("1 window, right away."));
        choose(&mut rt, What::Profile);
        click(&mut rt, "launch-tile");
        click(&mut rt, GO);
        let plans = vec![plan(Some("Farm"), Some("roblox://placeId=6284583030"))];
        assert_eq!(sent(&end), [UiCommand::Launch(order(plans, 3500))]);
        let farm = rt
            .state
            .config
            .profile(1)
            .map(|farm| (farm.windows, farm.tile));
        assert_eq!(farm, Some((4, true)), "the saved profile is as it was");
    }

    #[test]
    fn a_typed_game_is_launched_and_remembered_once() {
        let (mut rt, end) = dialog(|_| {});
        let link = "roblox://placeId=42&linkCode=777";
        for _ in 0..2 {
            type_link(
                &mut rt,
                "https://www.roblox.com/games/42/Name?privateServerLinkCode=777",
            );
            assert!(words(&rt).contains("Place 42 · private server"));
            press(&mut rt, Key::Enter);
            let (config, launched) = configured_and_launched(&end);
            assert_eq!(launched, order(vec![plan(None, Some(link))], 2000));
            let game = Game {
                name: "Place 42 · private server".into(),
                link: link.into(),
            };
            assert_eq!(config.recent, [game]);
            rt.update(|s, _| s.open_launch());
            settle(&mut rt);
        }
    }

    #[test]
    fn links_that_lead_nowhere_are_refused_with_the_reason() {
        let (mut rt, end) = dialog(|_| {});
        type_link(&mut rt, "adopt me");
        assert!(!shows(&rt, "error"), "still typing");
        assert!(blocked(&rt, GO).is_some_and(|why| why.starts_with("No place ID in that")));
        press(&mut rt, Key::Enter);
        assert!(shows(&rt, "error") && words(&rt).contains("No place ID in that"));
        type_text(&mut rt, " 5");
        assert!(!shows(&rt, "error"), "a change gets another chance");
        press(&mut rt, Key::Tab);
        assert!(shows(&rt, "error"), "done typing");
        assert_eq!(sent(&end), []);
    }

    #[test]
    fn a_login_link_never_stays_on_screen() {
        let (mut rt, end) = dialog(|_| {});
        type_link(&mut rt, "roblox-player:1+launchmode:play+gameinfo:TICKET");
        press(&mut rt, Key::Command('z'));
        let seen = words(&rt);
        assert!(!seen.contains("TICKET") && seen.contains("login ticket"));
        press(&mut rt, Key::Enter);
        assert!(shows(&rt, "launch-dialog") && sent(&end).is_empty());
    }

    #[test]
    fn a_recent_place_keeps_the_typed_link_and_hides_its_code() {
        let (mut rt, end) = open(WIDE, scenes::launch_dialog);
        type_link(&mut rt, "42");
        click(&mut rt, "launch-recent-1");
        assert!(shows(&rt, "launch-picked") && !shows(&rt, LINK));
        let seen = words(&rt);
        assert!(seen.contains("Trading with friends") && seen.contains("private server"));
        assert!(!format!("{:?}", rt.elements()).contains("5550199"));

        click(&mut rt, "launch-unpick");
        assert!(
            words(&rt).contains("Place 42"),
            "what was typed is still there"
        );
        assert!(rt.state.modal.is_some());

        click(&mut rt, "launch-recent-1");
        press(&mut rt, Key::Enter);
        let (config, launched) = configured_and_launched(&end);
        let link = "roblox://placeId=920587237&linkCode=5550199";
        assert_eq!(launched, order(vec![plan(None, Some(link))], 2000));
        let names: Vec<&str> = config
            .recent
            .iter()
            .map(|game| game.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Trading with friends", "Adopt Me!", "Place 6284583030"]
        );
    }

    #[test]
    fn adding_to_the_queue_holds_the_windows_and_says_so() {
        let (mut rt, end) = dialog(|s| s.config.interface.launch_count = 3);
        click(&mut rt, "launch-queue");
        assert!(configured_and_launched(&end).1.hold);
        assert!(words(&rt).contains("Added 3 windows to the queue"));
        assert!(rt.state.modal.is_none());
    }

    #[test]
    fn saving_as_a_profile_takes_everything_along() {
        let (mut rt, end) = dialog(|_| {});
        type_link(&mut rt, "42");
        rt.focus_by_role("spinbutton", "Windows");
        type_text(&mut rt, "4");
        click(&mut rt, "launch-tile");
        click(&mut rt, "launch-save");
        let Some(Modal::EditProfile(form)) = &rt.state.modal else {
            panic!("the editor is open")
        };
        let expected = Profile {
            alias: "Place 42".into(),
            link: Some("roblox://placeId=42".into()),
            windows: 4,
            tile: true,
            ..Profile::default()
        };
        assert_eq!(form.profile, expected);
        assert_eq!(sent(&end), []);
    }

    #[test]
    fn a_system_without_tiling_says_so_and_never_tiles() {
        let features = Features {
            simulated: false,
            tiling: false,
            autostart: true,
        };
        let system = SystemInfo {
            elevated: false,
            features,
        };
        let (mut rt, end) = open(WIDE, |s| {
            scenes::launch_dialog(s);
            s.apply(UiEvent::System(system), 0.0);
        });
        choose(&mut rt, What::Profile);
        assert!(words(&rt).contains("can't arrange windows on this system"));
        click(&mut rt, GO);
        assert!(matches!(&sent(&end)[..], [UiCommand::Launch(order)] if !order.tile));
    }

    #[test]
    fn escape_closes_the_open_list_before_the_dialog() {
        let (mut rt, _end) = open(WIDE, scenes::launch_dialog);
        choose(&mut rt, What::Profile);
        click(&mut rt, "launch-profile-trigger");
        assert!(shows(&rt, "launch-profile-option-2"));
        press(&mut rt, Key::Escape);
        assert!(!shows(&rt, "launch-profile-option-2") && shows(&rt, "launch-dialog"));
        press(&mut rt, Key::Escape);
        assert!(!shows(&rt, "launch-dialog"));
    }

    #[test]
    fn every_choice_fits_the_smallest_window_and_is_accessible() {
        for what in [What::Home, What::Profile, What::Game] {
            let (mut rt, _end) = open(MIN_SIZE, scenes::launch_dialog);
            choose(&mut rt, what);
            let issues = rt.a11y_audit();
            assert!(issues.is_empty(), "{what:?}: {issues:#?}");
            let wrong = misfits(&rt, MIN_SIZE);
            assert!(wrong.is_empty(), "{what:?}: {wrong:#?}");
        }
    }

    #[test]
    fn the_plan_is_said_in_words() {
        for (windows, delay_ms, waiting, words) in [
            (1, 2000, 0, "1 window, right away."),
            (1, 2000, 2, "1 window, after the 2 already waiting."),
            (2, 1500, 0, "2 windows, 1.5 s apart."),
            (3, 0, 0, "3 windows, one right after the other."),
            (3, 0, 1, "3 windows, after the 1 already waiting."),
            (3, 100, 0, "3 windows, one every 0.1 s."),
            (
                4,
                3500,
                0,
                "4 windows, one every 3.5 s, the last after about 11 s.",
            ),
            (
                4,
                3500,
                5,
                "4 windows, one every 3.5 s, after the 5 already waiting.",
            ),
            (
                10,
                20_000,
                0,
                "10 windows, one every 20 s, the last after about 3 min.",
            ),
        ] {
            assert_eq!(outlook(windows, delay_ms, waiting), words);
        }
    }
}
