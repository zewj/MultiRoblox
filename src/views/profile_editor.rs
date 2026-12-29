//! The dialog that creates and edits a launch profile.

use super::{Room, profiles};
use crate::backend::Notice;
use crate::components::modal::Dialog;
use crate::components::{Button, form, icons};
use crate::config::{MAX_STAGGER_MS, MAX_WINDOWS, Profile};
use crate::error::ErrorInfo;
use crate::motion;
use crate::state::{Modal, Ui};
use crate::theme::theme;
use crate::{redact, util};
use rune::{El, FileDialogOptions, Key, TextEdit, Tx, row, text};
use rune_kit::{NumberField, NumberFieldState, TextArea, TextInput};

/// High enough for number fields to get stepper buttons of 24 px. Lower ones are hard to hit.
const FIELD_HEIGHT: f32 = 32.0;

/// Everything that can be filled in wrong, from the top of the dialog to the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Tags,
    Link,
    Windows,
    Delay,
    Args,
    Notes,
}

impl Field {
    const ALL: [Field; 7] = [
        Field::Name,
        Field::Tags,
        Field::Link,
        Field::Windows,
        Field::Delay,
        Field::Args,
        Field::Notes,
    ];

    fn key(self) -> &'static str {
        match self {
            Field::Name => "profile-name",
            Field::Tags => "profile-tags",
            Field::Link => "profile-link",
            Field::Windows => "profile-windows",
            Field::Delay => "profile-delay",
            Field::Args => "profile-args",
            Field::Notes => "profile-notes",
        }
    }

    /// The field together with its label and its hint or error.
    fn whole(self) -> String {
        format!("{}-field", self.key())
    }

    fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Tags => "Tags",
            Field::Link => "What to open",
            Field::Windows => "Windows",
            Field::Delay => "Delay between windows",
            Field::Args => "Extra arguments",
            Field::Notes => "Notes",
        }
    }
}

pub struct ProfileForm {
    /// Keeps its id, so saving replaces it. A new or copied profile has none.
    pub profile: Profile,
    name: TextEdit,
    link: TextEdit,
    /// A link that carries a server code. It is described, never shown.
    private_link: Option<String>,
    windows: NumberFieldState,
    own_delay: bool,
    delay: NumberFieldState,
    args: TextEdit,
    tags: TextEdit,
    notes: TextEdit,
    /// Fields whose problems may show: they were left once, or saving was tried.
    checked: [bool; Field::ALL.len()],
    /// The paste that was just turned away, and why.
    refused: Option<(Field, &'static str)>,
}

impl ProfileForm {
    pub fn new(profile: Profile) -> Self {
        let (private_link, link) = match &profile.link {
            Some(link) if carries_code(link) => (Some(link.clone()), String::new()),
            Some(link) => (None, short_link(link).to_owned()),
            None => (None, String::new()),
        };
        // Focused from the first frame, or its edge would only light up with the next redraw.
        let mut name = TextEdit::new(profile.alias.clone());
        name.focused = true;
        Self {
            name,
            link: TextEdit::new(link),
            private_link,
            windows: NumberFieldState::new(Some(f64::from(profile.windows))),
            own_delay: profile.stagger_ms.is_some(),
            delay: NumberFieldState::new(profile.stagger_ms.map(|ms| ms as f64)),
            args: TextEdit::new(profile.args.clone()),
            tags: TextEdit::new(profile.tags.join(", ")),
            notes: TextEdit::new(profile.notes.clone()),
            checked: [false; Field::ALL.len()],
            refused: None,
            profile,
        }
    }

    fn text(&mut self, field: Field) -> Option<&mut TextEdit> {
        match field {
            Field::Name => Some(&mut self.name),
            Field::Link => Some(&mut self.link),
            Field::Args => Some(&mut self.args),
            Field::Tags => Some(&mut self.tags),
            Field::Notes => Some(&mut self.notes),
            Field::Windows | Field::Delay => None,
        }
    }

    fn number(&mut self, field: Field) -> Option<&mut NumberFieldState> {
        match field {
            Field::Windows => Some(&mut self.windows),
            Field::Delay => Some(&mut self.delay),
            Field::Name | Field::Link | Field::Args | Field::Tags | Field::Notes => None,
        }
    }

    /// The link to store. `None` opens the Roblox home screen.
    fn target(&self) -> Result<Option<String>, String> {
        let typed = self.link.text.trim();
        match &self.private_link {
            Some(link) => Ok(Some(link.clone())),
            None if typed.is_empty() => Ok(None),
            None => util::parse_link(typed).map(Some),
        }
    }

    fn tag_list(&self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        for tag in self.tags.text.split(',').map(str::trim) {
            if !tag.is_empty() && !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                tags.push(tag.to_owned());
            }
        }
        tags
    }

    fn problem(&self, field: Field) -> Option<String> {
        let secret = |text: &TextEdit| redact::login_secret(&text.text).map(str::to_owned);
        match field {
            Field::Name if self.name.text.trim().is_empty() => {
                Some("Give the profile a name.".into())
            }
            Field::Name => secret(&self.name),
            Field::Link => self.target().err(),
            Field::Windows => settled(&self.windows)
                .is_none()
                .then(|| format!("Enter a number from 1 to {MAX_WINDOWS}.")),
            Field::Delay => (self.own_delay && settled(&self.delay).is_none())
                .then(|| format!("Enter a number from 0 to {MAX_STAGGER_MS}.")),
            Field::Args => secret(&self.args).or_else(|| util::split_args(&self.args.text).err()),
            Field::Tags => secret(&self.tags),
            Field::Notes => secret(&self.notes),
        }
    }

    /// The problem to show now, so nobody is told off in the middle of a word.
    fn error(&self, field: Field) -> Option<String> {
        match self.refused {
            Some((at, why)) if at == field => Some(why.to_owned()),
            _ if self.checked[field as usize] => self.problem(field),
            _ => None,
        }
    }

    /// Takes a link with a server code out of its field, where anyone could read it.
    fn hide_code(&mut self, link: String) -> bool {
        let hide = carries_code(&link);
        if hide {
            self.private_link = Some(link);
            self.link.clear();
        }
        hide
    }

    /// The finished profile, or the first field that needs another look.
    fn finish(&self) -> Result<Profile, Field> {
        if let Some(bad) = Field::ALL.into_iter().find(|f| self.problem(*f).is_some()) {
            return Err(bad);
        }
        let windows = settled(&self.windows).ok_or(Field::Windows)?;
        Ok(Profile {
            alias: self.name.text.trim().to_owned(),
            link: self.target().map_err(|_| Field::Link)?,
            windows: windows as u32,
            stagger_ms: settled(&self.delay)
                .filter(|_| self.own_delay)
                .map(|ms| ms as u64),
            args: self.args.text.trim().to_owned(),
            tags: self.tag_list(),
            notes: self.notes.text.trim().to_owned(),
            ..self.profile.clone()
        })
    }
}

fn carries_code(link: &str) -> bool {
    redact::line(link) != link
}

/// Just the place ID when a link holds nothing else, because that is what people type.
fn short_link(link: &str) -> &str {
    link.strip_prefix("roblox://placeId=")
        .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or(link)
}

/// The number as it stands in the field, if it is one the field accepts.
fn settled(number: &NumberFieldState) -> Option<f64> {
    let empty = number.text().trim().is_empty();
    number.value().filter(|_| !empty && !number.is_invalid())
}

/// The form in the open dialog. Late answers find none and change nothing.
fn opened(s: &mut Ui) -> Option<&mut ProfileForm> {
    match &mut s.modal {
        Some(Modal::EditProfile(form)) => Some(form),
        _ => None,
    }
}

fn save(s: &mut Ui, tx: &mut Tx) {
    let Some(form) = opened(s) else {
        return;
    };
    match form.finish() {
        Ok(profile) => {
            s.modal = None;
            let mut id = profile.id;
            s.change(|config| id = config.put_profile(profile), tx);
            tx.scroll_into_view(profiles::row_key(id));
        }
        Err(bad) => {
            form.checked = [true; Field::ALL.len()];
            tx.focus(bad.key(), true);
            tx.scroll_into_view(bad.whole());
        }
    }
}

fn edited(s: &mut Ui) {
    if let Some(form) = opened(s) {
        form.refused = None;
    }
}

/// Catches login secrets and server codes before the field shows them.
fn pasted(s: &mut Ui, field: Field, words: &str, tx: &mut Tx) -> bool {
    let Some(form) = opened(s) else {
        return false;
    };
    form.refused = redact::login_secret(words).map(|why| (field, why));
    if field == Field::Link && util::parse_link(words).is_ok_and(|link| form.hide_code(link)) {
        // The link field is gone now, and Enter should still save.
        tx.focus(Field::Windows.key(), true);
        return true;
    }
    form.refused.is_some()
}

fn focus_moved(s: &mut Ui, field: Field, focused: bool, tx: &mut Tx) {
    if focused {
        // A click must not move the field away from under the pointer.
        if tx.focus_visible() {
            tx.scroll_into_view(field.whole());
        }
        return;
    }
    let Some(form) = opened(s) else {
        return;
    };
    // Someone who only passed through an empty field did nothing wrong yet.
    if form.text(field).is_none_or(|text| !text.text.is_empty()) {
        form.checked[field as usize] = true;
    }
    if field == Field::Link
        && let Ok(Some(link)) = form.target()
    {
        form.hide_code(link);
    }
}

fn choose_player(_: &mut Ui, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose the Roblox player".into(),
        ..FileDialogOptions::new().filter("Programs", &["exe"])
    };
    tx.open_file(options, |s: &mut Ui, picked, tx| match picked {
        Ok(Some(path)) => {
            if let Some(form) = opened(s) {
                form.profile.exe = Some(path);
            }
        }
        Ok(None) => {}
        Err(error) => {
            let error = ErrorInfo {
                summary: "The file window didn't open".into(),
                cause: "Windows couldn't show it. Trying again usually works.".into(),
                code: error.0,
                recovery: None,
            };
            s.toasts.push(Notice::Error(error), tx.clock());
        }
    });
}

fn labelled(form: &ProfileForm, field: Field, hint: &str, control: El) -> El {
    form::field(field.label(), hint, form.error(field).as_deref(), control).key(field.whole())
}

/// A single line of text. Enter in it saves.
fn input(form: &ProfileForm, field: Field, value: &TextEdit, hint: &str) -> El {
    let error = form.error(field);
    let mut input = TextInput::new(value)
        .label(field.label())
        .description(error.as_deref().unwrap_or(hint))
        .width(None)
        .height(FIELD_HEIGHT)
        .invalid(error.is_some())
        .on_edit_opt(move |s: &mut Ui| opened(s)?.text(field))
        .on_change(|s: &mut Ui, _| edited(s))
        .on_input_paste(move |s: &mut Ui, content, tx| pasted(s, field, content.text(), tx))
        .on_focus_change(move |s: &mut Ui, focused, tx| focus_moved(s, field, focused, tx))
        .on_submit(save);
    if field == Field::Name {
        input = input.autofocus();
    }
    input.build(&theme().kit).key(field.key())
}

fn identity(form: &ProfileForm) -> El {
    let hint = "Separate them with commas.";
    let name = input(form, Field::Name, &form.name, "");
    let tags = input(form, Field::Tags, &form.tags, hint);
    row()
        .w_full()
        .gap(theme().space.lg)
        .items_start()
        .child(labelled(form, Field::Name, "", name).w(0.0).grow(1.0))
        .child(labelled(form, Field::Tags, hint, tags).w(0.0).grow(1.0))
}

fn number(form: &ProfileForm, field: Field, value: &NumberFieldState, max: f64, step: f64) -> El {
    let (min, suffix) = if field == Field::Delay {
        (0.0, "ms")
    } else {
        (1.0, "")
    };
    NumberField::new(value)
        .label(field.label())
        .height(FIELD_HEIGHT)
        .range(min..=max)
        .integer()
        .step(step)
        .stepper(true)
        .suffix(suffix)
        .allow_empty(false)
        .preserve_invalid_draft(true)
        .invalid(form.error(field).is_some())
        .on_edit_opt(move |s: &mut Ui| opened(s)?.number(field))
        .on_focus_change(move |s: &mut Ui, focused, tx| focus_moved(s, field, focused, tx))
        .on_key(|s: &mut Ui, event, tx| {
            let enter = event.key == Key::Enter;
            if enter {
                save(s, tx);
            }
            enter
        })
        .build(&theme().kit)
        .key(field.key())
}

/// Something that is picked instead of typed, with the buttons that change it.
fn picked(words: &str, actions: Vec<El>) -> El {
    let t = theme();
    row()
        .w_full()
        .min_h(FIELD_HEIGHT)
        .gap(t.space.sm)
        .center_y()
        .child(
            text(words)
                .font(t.ty.body)
                .color(t.c.text_primary)
                .w(0.0)
                .grow(1.0)
                .truncate_middle()
                .help_when_truncated(words),
        )
        .children(actions)
}

fn link(form: &ProfileForm) -> El {
    let field = Field::Link;
    if let Some(link) = &form.private_link {
        let replace = Button::new("Replace link")
            .key("profile-link-replace")
            .small()
            .on_press(|s, tx| {
                if let Some(form) = opened(s) {
                    form.private_link = None;
                    tx.focus(Field::Link.key(), tx.by_keys());
                }
            });
        return labelled(
            form,
            field,
            "The server code is saved with the profile but never shown.",
            picked(&profiles::destination(Some(link)), vec![replace]),
        );
    }
    let hint = match form.target() {
        Ok(Some(link)) => format!("Opens {}", util::describe_link(&link)),
        Ok(None) | Err(_) => {
            "A place ID or a roblox.com link. Leave it empty for the Roblox home screen.".into()
        }
    };
    let saved = form
        .profile
        .link
        .as_deref()
        .filter(|link| carries_code(link));
    let keep = saved.map(|_| {
        Button::new("Keep the saved link")
            .key("profile-link-keep")
            .small()
            .on_press(|s, _| {
                if let Some(form) = opened(s) {
                    form.private_link = form.profile.link.clone();
                    form.link.clear();
                    form.refused = None;
                }
            })
    });
    let control = row()
        .w_full()
        .gap(theme().space.sm)
        .center_y()
        .child(input(form, field, &form.link, &hint).w(0.0).grow(1.0))
        .children(keep);
    labelled(form, field, &hint, control)
}

fn windows(s: &Ui, form: &ProfileForm) -> El {
    let t = theme();
    let count = labelled(
        form,
        Field::Windows,
        &format!("1 to {MAX_WINDOWS}"),
        number(
            form,
            Field::Windows,
            &form.windows,
            f64::from(MAX_WINDOWS),
            1.0,
        ),
    );

    let default = s.config.rules.stagger_ms;
    let kinds = [form::Choice::new("Default"), form::Choice::new("Custom")];
    let kind = form::choices(
        "profile-delay-kind",
        Field::Delay.label(),
        &kinds,
        usize::from(form.own_delay),
        |s, picked, _| {
            let default = s.config.rules.stagger_ms;
            if let Some(form) = opened(s) {
                form.own_delay = picked == 1;
                if form.delay.is_empty() {
                    form.delay.set_value(Some(default as f64));
                }
            }
        },
    );
    let own = form.own_delay.then(|| {
        number(
            form,
            Field::Delay,
            &form.delay,
            MAX_STAGGER_MS as f64,
            500.0,
        )
        .transition(motion::fade())
    });
    let hint = match (form.own_delay, settled(&form.delay)) {
        (false, _) => format!("{}, set in Queue & rules", profiles::seconds(default)),
        (true, Some(ms)) => format!("{} after each window", profiles::seconds(ms as u64)),
        (true, None) => format!("0 to {MAX_STAGGER_MS} ms"),
    };
    let delay = labelled(
        form,
        Field::Delay,
        &hint,
        row()
            .min_h(FIELD_HEIGHT)
            .gap(t.space.sm)
            .center_y()
            .child(kind)
            .children(own),
    );
    row()
        .w_full()
        .gap(t.space.lg)
        .items_start()
        .child(count.w(160.0))
        .child(delay.w(0.0).grow(1.0))
}

fn arrange(s: &Ui, form: &ProfileForm) -> El {
    let layout = s.config.rules.tile_layout.label().to_lowercase();
    let blocked = !s.features().tiling;
    form::toggle(
        "profile-tile",
        "Arrange the windows afterwards",
        &format!("Uses the {layout} layout from Queue & rules."),
        form.profile.tile,
        blocked.then_some("Arranging windows isn't supported on this system."),
        |s, on, _| {
            if let Some(form) = opened(s) {
                form.profile.tile = on;
            }
        },
    )
}

fn player(form: &ProfileForm) -> El {
    let own = form.profile.exe.as_deref().map(|exe| exe.to_string_lossy());
    let choose = Button::new(if own.is_some() {
        "Change"
    } else {
        "Choose a player"
    })
    .key("profile-player-choose")
    .icon(&icons::FOLDER)
    .small()
    .on_press(choose_player);
    let clear = own.is_some().then(|| {
        Button::new("Use the player from Settings")
            .key("profile-player-clear")
            .icon(&icons::CLOSE)
            .icon_only(true)
            .quiet()
            .small()
            .on_press(|s, _| {
                if let Some(form) = opened(s) {
                    form.profile.exe = None;
                }
            })
    });
    let words = own.as_deref().map(redact::line);
    form::field(
        "Roblox player",
        "",
        None,
        picked(
            words.as_deref().unwrap_or("The one from Settings"),
            std::iter::once(choose).chain(clear).collect(),
        ),
    )
}

fn notes(form: &ProfileForm) -> El {
    let field = Field::Notes;
    let hint = "Leave out passwords and login cookies. MultiRoblox won't save them.";
    let error = form.error(field);
    let area = TextArea::new(&form.notes)
        .label(field.label())
        .description(error.as_deref().unwrap_or(hint))
        .width(None)
        .auto_grow(2, 6)
        .invalid(error.is_some())
        .on_edit_opt(move |s: &mut Ui| opened(s)?.text(field))
        .on_change(|s: &mut Ui, _| edited(s))
        .on_input_paste(move |s: &mut Ui, content, tx| pasted(s, field, content.text(), tx))
        .on_focus_change(move |s: &mut Ui, focused, tx| focus_moved(s, field, focused, tx))
        .build(&theme().kit)
        .key(field.key());
    labelled(form, field, hint, area)
}

fn arguments(form: &ProfileForm) -> El {
    let hint = "Passed to Roblox when it starts. Quotes keep words together.";
    let input = input(form, Field::Args, &form.args, hint);
    labelled(form, Field::Args, hint, input)
}

pub fn view(s: &Ui, form: &ProfileForm, room: Room, _layer: &mut Vec<El>) -> El {
    let (title, done) = if form.profile.id == 0 {
        ("New profile", "Create profile")
    } else {
        ("Edit profile", "Save changes")
    };
    Dialog {
        key: "profile-dialog",
        title: title.into(),
        width: 560.0,
        body: vec![
            identity(form),
            link(form),
            windows(s, form),
            arrange(s, form),
            player(form),
            arguments(form),
            notes(form),
        ],
        buttons: vec![
            Button::new("Cancel")
                .key("profile-cancel")
                .on_press(|s, _| s.modal = None),
            Button::new(done)
                .key("profile-save")
                .primary()
                .on_press(save),
        ],
    }
    .build((room.width, room.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::backend::{Features, SystemInfo, UiCommand, UiEvent};
    use crate::state::Page;
    use crate::worker::WorkerEnd;
    use rune::Runtime;

    const PRIVATE: &str = "roblox://placeId=42&linkCode=SECRETCODE";
    const COOKIE: &str = "_|WARNING:-DO-NOT-SHARE-THIS.--|_ABC123";
    const NO_COOKIES: &str =
        "This looks like a Roblox login cookie. MultiRoblox never stores those.";
    const NO_PASSWORDS: &str =
        "This looks like a password or token. MultiRoblox never stores those.";

    fn farm() -> Profile {
        Profile {
            id: 7,
            alias: "Farm".into(),
            link: Some("roblox://placeId=42".into()),
            windows: 3,
            stagger_ms: Some(1500),
            tile: true,
            exe: Some("C:/Roblox/RobloxPlayerBeta.exe".into()),
            args: r#"--fps "60 max""#.into(),
            tags: vec!["farm".into(), "night".into()],
            notes: "First line\nSecond line".into(),
        }
    }

    fn editing(profile: Profile, size: (f32, f32)) -> (Runtime<Ui>, WorkerEnd) {
        open(size, |s| {
            s.page = Page::Profiles;
            s.modal = Some(Modal::EditProfile(Box::new(ProfileForm::new(profile))));
        })
    }

    fn write(rt: &mut Runtime<Ui>, words: &str) {
        press(rt, Key::Text(words.into()));
    }

    /// Goes to a field and replaces what it holds.
    fn fill(rt: &mut Runtime<Ui>, field: Field, words: &str) {
        click(rt, field.key());
        press(rt, Key::Command('a'));
        press(rt, Key::Backspace);
        if !words.is_empty() {
            write(rt, words);
        }
    }

    fn says(rt: &Runtime<Ui>, words: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn focused(rt: &Runtime<Ui>) -> String {
        let focused = rt.elements().into_iter().find(|e| e.focused);
        focused.map(|e| e.path).unwrap_or_default()
    }

    /// Whether the whole field shows between the title and the buttons.
    fn in_view(rt: &Runtime<Ui>, field: Field) -> bool {
        let [_, body_top, _, body_height] = rect(rt, "dialog-body");
        let [_, top, _, height] = rect(rt, &field.whole());
        top >= body_top - 0.5 && top + height <= body_top + body_height + 0.5
    }

    /// Everything that is drawn or read aloud.
    fn on_screen(rt: &Runtime<Ui>) -> String {
        format!("{:?} {:?}", rt.elements(), rt.accessibility_json())
    }

    /// The profiles in the settings that were just handed to the worker.
    fn saved(end: &WorkerEnd) -> Vec<Profile> {
        match sent(end).pop() {
            Some(UiCommand::Configure(config)) => config.profiles,
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_new_profile_is_typed_in_and_saved_with_enter() {
        let (mut rt, end) = editing(Profile::default(), WIDE);
        write(&mut rt, "Night farm");
        fill(&mut rt, Field::Tags, "a, b,, A ");
        fill(
            &mut rt,
            Field::Link,
            "https://www.roblox.com/games/1818/Crossroads",
        );
        assert!(says(&rt, "Opens place 1818"));
        fill(&mut rt, Field::Args, "--fps 60");
        fill(&mut rt, Field::Notes, "Lower the graphics");
        fill(&mut rt, Field::Windows, "3");
        press(&mut rt, Key::Enter);
        assert!(!shows(&rt, "profile-dialog"));
        let expected = Profile {
            id: 1,
            alias: "Night farm".into(),
            link: Some("roblox://placeId=1818".into()),
            windows: 3,
            args: "--fps 60".into(),
            tags: vec!["a".into(), "b".into()],
            notes: "Lower the graphics".into(),
            ..Profile::default()
        };
        assert_eq!(saved(&end), [expected]);
        assert!(shows(&rt, "profile-1"));
    }

    #[test]
    fn an_untouched_profile_saves_as_it_was() {
        for link in [
            None,
            Some("roblox://placeId=42"),
            Some("roblox://placeId=42&launchData=x"),
            Some("roblox://experiences/start"),
            Some(PRIVATE),
        ] {
            let profile = Profile {
                link: link.map(str::to_owned),
                ..farm()
            };
            assert_eq!(ProfileForm::new(profile.clone()).finish(), Ok(profile));
        }
        let plain = Profile {
            alias: "Plain".into(),
            ..Profile::default()
        };
        assert_eq!(ProfileForm::new(plain.clone()).finish(), Ok(plain));
    }

    #[test]
    fn every_mistake_is_explained_at_its_field_and_stops_the_save() {
        for (field, typed, words) in [
            (Field::Name, "", "Give the profile a name."),
            (Field::Name, "token=abc", NO_PASSWORDS),
            (Field::Tags, "alts, password=x", NO_PASSWORDS),
            (
                Field::Link,
                "hello",
                "No place ID in that. Paste a roblox.com/games link or just the number.",
            ),
            (
                Field::Link,
                "roblox-player:1+gameinfo:abc",
                "This link carries a login ticket. Use a roblox.com game link or a place ID instead.",
            ),
            (Field::Windows, "0", "Enter a number from 1 to 10."),
            (Field::Windows, "11", "Enter a number from 1 to 10."),
            (Field::Windows, "", "Enter a number from 1 to 10."),
            (Field::Delay, "20001", "Enter a number from 0 to 20000."),
            (Field::Delay, "", "Enter a number from 0 to 20000."),
            (
                Field::Args,
                "--name \"open",
                "A quote is missing its closing quote.",
            ),
            (Field::Args, "password=x", NO_PASSWORDS),
            (Field::Notes, COOKIE, NO_COOKIES),
        ] {
            let (mut rt, end) = editing(farm(), WIDE);
            fill(&mut rt, field, typed);
            click(&mut rt, "profile-save");
            assert!(says(&rt, words), "{field:?} with {typed:?}");
            assert!(focused(&rt).contains(field.key()), "{field:?}");
            assert!(shows(&rt, "profile-dialog") && sent(&end).is_empty());

            fill(&mut rt, field, "5");
            assert!(!says(&rt, words), "{field:?} is fine now");
            click(&mut rt, "profile-save");
            assert_eq!(saved(&end).len(), 1, "{field:?}");
        }
    }

    #[test]
    fn tab_brings_fields_into_view_and_a_click_leaves_them_in_place() {
        let (mut rt, _end) = editing(farm(), MIN_SIZE);
        let before = rect(&rt, Field::Windows.key());
        click(&mut rt, Field::Windows.key());
        assert_eq!(rect(&rt, Field::Windows.key()), before);
        assert!(!in_view(&rt, Field::Notes));
        while !focused(&rt).contains(Field::Notes.key()) {
            press(&mut rt, Key::Tab);
            assert!(!focused(&rt).contains("dialog-close"), "it was passed by");
        }
        assert!(in_view(&rt, Field::Notes) && !in_view(&rt, Field::Name));
    }

    #[test]
    fn the_topmost_mistake_gets_the_focus() {
        let (mut rt, end) = editing(farm(), MIN_SIZE);
        fill(&mut rt, Field::Name, "");
        fill(&mut rt, Field::Windows, "99");
        rt.update(|_, tx| tx.scroll_into_view(Field::Notes.whole()));
        settle(&mut rt);
        assert!(!in_view(&rt, Field::Name));
        click(&mut rt, "profile-save");
        assert!(focused(&rt).contains(Field::Name.key()));
        assert!(in_view(&rt, Field::Name));
        assert!(says(&rt, "Give the profile a name."));
        assert!(says(&rt, "Enter a number from 1 to 10."));
        assert!(sent(&end).is_empty());
    }

    #[test]
    fn nobody_is_corrected_in_the_middle_of_a_word() {
        let (mut rt, _end) = editing(Profile::default(), WIDE);
        let mistake = "No place ID in that. Paste a roblox.com/games link or just the number.";
        fill(&mut rt, Field::Link, "hello");
        assert!(!says(&rt, mistake));
        click(&mut rt, Field::Args.key());
        assert!(says(&rt, mistake));
        assert!(
            !says(&rt, "Give the profile a name."),
            "the empty name was only passed through"
        );
    }

    #[test]
    fn a_pasted_login_secret_never_gets_into_a_field() {
        for field in [
            Field::Name,
            Field::Tags,
            Field::Link,
            Field::Args,
            Field::Notes,
        ] {
            let (mut rt, end) = editing(farm(), WIDE);
            click(&mut rt, field.key());
            rt.paste(COOKIE);
            settle(&mut rt);
            assert!(!on_screen(&rt).contains("ABC123"), "{field:?}");
            assert!(says(&rt, NO_COOKIES), "{field:?}");
            write(&mut rt, "5");
            assert!(!says(&rt, NO_COOKIES), "{field:?}");
            click(&mut rt, "profile-save");
            assert!(!format!("{:?}", saved(&end)).contains("ABC123"));
        }
        let (mut rt, _end) = editing(farm(), WIDE);
        fill(&mut rt, Field::Name, "");
        rt.paste("Fishing");
        settle(&mut rt);
        rt.update(|s, _| assert_eq!(opened(s).expect("open").name.text, "Fishing"));
    }

    #[test]
    fn a_saved_server_code_is_described_and_never_shown() {
        let profile = Profile {
            link: Some(PRIVATE.into()),
            ..farm()
        };
        let (mut rt, end) = editing(profile.clone(), WIDE);
        assert!(says(&rt, "Place 42 · private server"));
        assert!(!on_screen(&rt).contains("SECRETCODE"));

        click(&mut rt, "profile-link-replace");
        assert!(focused(&rt).contains(Field::Link.key()));
        assert!(!on_screen(&rt).contains("SECRETCODE"));
        write(&mut rt, "7");
        click(&mut rt, "profile-link-keep");
        assert!(says(&rt, "Place 42 · private server"));
        click(&mut rt, "profile-save");
        let kept = Profile { id: 1, ..profile };
        assert_eq!(saved(&end), [kept]);
    }

    #[test]
    fn a_new_server_code_is_hidden_right_away() {
        let link = "https://www.roblox.com/games/42/Name?privateServerLinkCode=SECRETCODE";
        let (mut rt, end) = editing(farm(), WIDE);
        click(&mut rt, Field::Link.key());
        rt.paste(link);
        rt.frame(1.0 / 60.0);
        assert!(!on_screen(&rt).contains("SECRETCODE"));
        settle(&mut rt);
        assert!(says(&rt, "Place 42 · private server"));
        press(&mut rt, Key::Enter);
        assert_eq!(saved(&end)[0].link.as_deref(), Some(PRIVATE));

        let (mut rt, end) = editing(farm(), WIDE);
        fill(&mut rt, Field::Link, link);
        click(&mut rt, Field::Args.key());
        assert!(says(&rt, "Place 42 · private server"));
        assert!(!on_screen(&rt).contains("SECRETCODE"));
        click(&mut rt, "profile-save");
        assert_eq!(saved(&end)[0].link.as_deref(), Some(PRIVATE));
    }

    #[test]
    fn the_delay_follows_the_rule_until_it_gets_its_own() {
        let plain = Profile {
            alias: "Plain".into(),
            windows: 2,
            ..Profile::default()
        };
        let (mut rt, end) = editing(plain.clone(), WIDE);
        assert!(says(&rt, "2 seconds, set in Queue & rules"));
        assert!(!shows(&rt, Field::Delay.key()));
        click(&mut rt, "segment1");
        assert!(says(&rt, "2 seconds after each window"));
        fill(&mut rt, Field::Delay, "3500");
        assert!(says(&rt, "3.5 seconds after each window"));
        press(&mut rt, Key::Enter);
        assert_eq!(saved(&end)[0].stagger_ms, Some(3500));

        let (mut rt, end) = editing(farm(), WIDE);
        fill(&mut rt, Field::Delay, "99999");
        click(&mut rt, "segment0");
        click(&mut rt, "profile-save");
        assert_eq!(
            saved(&end)[0].stagger_ms,
            None,
            "a hidden field can't block"
        );
    }

    #[test]
    fn the_player_is_picked_shown_without_the_user_name_and_cleared() {
        let (mut rt, end) = editing(farm(), WIDE);
        click(&mut rt, "profile-player-choose");
        let picked = r"C:\Users\someone\Roblox\RobloxPlayerBeta.exe";
        assert!(rt.resolve_file_dialog(Some(picked.into())).is_ok());
        settle(&mut rt);
        assert!(says(&rt, r"%USERPROFILE%\Roblox\RobloxPlayerBeta.exe"));
        assert!(!on_screen(&rt).contains("someone"));
        click(&mut rt, "profile-player-clear");
        assert!(says(&rt, "The one from Settings"));

        click(&mut rt, "profile-player-choose");
        assert!(rt.resolve_file_dialog(None).is_ok());
        settle(&mut rt);
        click(&mut rt, "profile-save");
        assert_eq!(saved(&end)[0].exe, None, "cancelling picks nothing");
    }

    #[test]
    fn a_file_window_that_fails_is_reported() {
        let (mut rt, _end) = editing(farm(), WIDE);
        click(&mut rt, "profile-player-choose");
        rt.refuse_file_dialog("0x80004005");
        settle(&mut rt);
        rt.update(|s, _| {
            let [toast] = s.toasts.list() else {
                panic!("one toast")
            };
            assert!(matches!(&toast.notice, Notice::Error(error) if error.code == "0x80004005"));
        });
    }

    #[test]
    fn escape_and_cancel_close_without_saving() {
        for field in [Field::Name, Field::Windows, Field::Notes] {
            let (mut rt, end) = editing(farm(), WIDE);
            fill(&mut rt, field, "5");
            press(&mut rt, Key::Escape);
            assert!(!shows(&rt, "profile-dialog"), "Escape in {field:?}");
            assert!(sent(&end).is_empty());
        }
        let (mut rt, end) = editing(farm(), WIDE);
        click(&mut rt, "profile-cancel");
        assert!(!shows(&rt, "profile-dialog") && sent(&end).is_empty());
    }

    #[test]
    fn arranging_says_why_it_is_unavailable() {
        let (mut rt, end) = editing(farm(), WIDE);
        click(&mut rt, "profile-tile");
        click(&mut rt, "profile-save");
        assert!(!saved(&end)[0].tile);

        let (mut rt, end) = editing(farm(), WIDE);
        rt.update(|s, _| {
            let features = Features {
                simulated: true,
                tiling: false,
                autostart: false,
            };
            s.apply(
                UiEvent::System(SystemInfo {
                    elevated: false,
                    features,
                }),
                0.0,
            );
        });
        settle(&mut rt);
        assert!(says(
            &rt,
            "Arranging windows isn't supported on this system."
        ));
        click(&mut rt, "profile-tile");
        click(&mut rt, "profile-save");
        assert!(saved(&end)[0].tile, "the switch stays as it was");
    }
}
