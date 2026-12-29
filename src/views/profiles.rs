//! Saved launches: list, launch, queue, duplicate, delete.

use super::Room;
use super::profile_editor::ProfileForm;
use crate::backend::Target;
use crate::components::{Button, badge, icons, panel};
use crate::config::{Profile, ProfileId, TileLayout};
use crate::motion::{self, SPRING_LAYOUT, SPRING_SNAP};
use crate::state::{Modal, Ui};
use crate::theme::theme;
use crate::{redact, util};
use rune::{Cx, El, GrowthSpec, Icon, col, icon, row, text};
use rune_kit::Checkbox;

pub fn row_key(id: ProfileId) -> String {
    format!("profile-{id}")
}

/// "3.5 seconds"
pub fn seconds(ms: u64) -> String {
    let s = if ms == 1000 { "" } else { "s" };
    format!("{} second{s}", ms as f64 / 1000.0)
}

/// What a link opens, without its server code.
pub fn destination(link: Option<&str>) -> String {
    link.map_or(Target::Home, |link| Target::Link(link.to_owned()))
        .describe()
}

/// "4 windows, 3.5 seconds apart"
fn pace(profile: &Profile, default_ms: u64) -> String {
    let windows = util::count(profile.windows as usize, "window");
    if profile.windows < 2 {
        return windows;
    }
    let gap = match profile.stagger_ms.unwrap_or(default_ms) {
        0 => "no delay".to_owned(),
        ms => format!("{} apart", seconds(ms)),
    };
    let default = if profile.stagger_ms.is_none() {
        " (default)"
    } else {
        ""
    };
    format!("{windows}, {gap}{default}")
}

fn edit(s: &mut Ui, profile: Profile) {
    s.modal = Some(Modal::EditProfile(Box::new(ProfileForm::new(profile))));
}

fn edit_saved(s: &mut Ui, id: ProfileId) {
    if let Some(profile) = s.config.profile(id) {
        edit(s, profile.clone());
    }
}

fn duplicate(s: &mut Ui, id: ProfileId) {
    if let Some(profile) = s.config.profile(id) {
        let copy = Profile {
            id: 0,
            alias: format!("{} copy", profile.alias),
            ..profile.clone()
        };
        edit(s, copy);
    }
}

fn toggle(s: &mut Ui, id: ProfileId) {
    if !s.checked_profiles.remove(&id) {
        s.checked_profiles.insert(id);
    }
}

fn toggle_all(s: &mut Ui) {
    if s.checked_profiles.len() == s.config.profiles.len() {
        s.checked_profiles.clear();
    } else {
        s.checked_profiles = s.config.profiles.iter().map(|p| p.id).collect();
    }
}

fn layout_icon(layout: TileLayout) -> &'static Icon {
    match layout {
        TileLayout::Grid => &icons::GRID,
        TileLayout::Cascade => &icons::CASCADE,
        TileLayout::SideBySide => &icons::SIDE_BY_SIDE,
    }
}

/// A checkbox without words beside it. Its 16 px box alone is hard to hit, so the space around
/// it counts too.
fn check(checkbox: Checkbox, key: String) -> El {
    checkbox
        .hide_label()
        .build(&theme().kit)
        .key(key)
        .size(28.0, 28.0)
        .center()
        .mx(-6.0)
}

/// Checks all profiles at once, and starts the checked ones together.
fn selection(s: &Ui) -> El {
    let t = theme();
    let profiles = &s.config.profiles;
    let checked = s.checked_profiles.len();
    let windows: u32 = profiles
        .iter()
        .filter(|profile| s.checked_profiles.contains(&profile.id))
        .map(|profile| profile.windows)
        .sum();
    let words = if checked == 0 {
        util::count(profiles.len(), "profile")
    } else {
        format!(
            "{checked} selected, {}",
            util::count(windows as usize, "window")
        )
    };
    let actions = (checked > 0).then(|| {
        row()
            .key("profiles-selected")
            .gap(t.space.sm)
            .center_y()
            .transition(motion::fade())
            .child(
                Button::new("Clear selection")
                    .key("profiles-clear")
                    .quiet()
                    .small()
                    .on_press(|s, _| s.checked_profiles.clear()),
            )
            .child(
                Button::new("Launch selected")
                    .key("profiles-launch")
                    .icon(&icons::LAUNCH)
                    .small()
                    .on_press(|s, tx| s.launch_checked(tx)),
            )
    });
    row()
        .w_full()
        .h(44.0)
        .px(t.space.lg)
        .gap(t.space.md)
        .center_y()
        .child(check(
            Checkbox::new(checked == profiles.len())
                .indeterminate(checked > 0 && checked < profiles.len())
                .label("Select all profiles")
                .on_toggle(toggle_all),
            "profiles-check-all".into(),
        ))
        .child(
            text(words)
                .font(t.ty.small_number)
                .color(t.c.text_secondary)
                .grow(1.0),
        )
        .children(actions)
}

/// A line of small print that ends in "…" when there is no room, with the rest in its tooltip.
fn small_print(words: &str) -> El {
    let t = theme();
    text(words)
        .font(t.ty.small)
        .color(t.c.text_secondary)
        .shrink()
        .min_w(0.0)
        .truncate()
        .help_when_truncated(words)
}

fn profile_row(s: &Ui, profile: &Profile, narrow: bool) -> El {
    let t = theme();
    let id = profile.id;
    let key = row_key(id);
    let checked = s.checked_profiles.contains(&id);

    let check = check(
        Checkbox::new(checked)
            .label(format!("Select {}", profile.alias))
            .on_toggle(move |s: &mut Ui| toggle(s, id)),
        format!("{key}-check"),
    );

    let name = row()
        .w_full()
        .flex_wrap()
        .gap(6.0)
        .center_y()
        .child(
            text(profile.alias.as_str())
                .font(t.ty.label)
                .color(t.c.text_primary)
                .max_w_full()
                .truncate()
                .help_when_truncated(profile.alias.as_str()),
        )
        .children(
            profile
                .tags
                .iter()
                .map(|tag| badge::tag(tag).max_w_full().clip_x()),
        );
    let notes = profile
        .notes
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let about = col()
        .w(0.0)
        .grow(1.0)
        .gap(2.0)
        .child(name)
        .children((!notes.is_empty()).then(|| small_print(&notes)));

    let layout = s.config.rules.tile_layout;
    let arranged = profile.tile.then(|| {
        row()
            .gap(t.space.xs)
            .center_y()
            .help("Arranges every open client once these are open")
            .child(
                icon(layout_icon(layout), 13.0)
                    .color(t.c.icon_muted)
                    .a11y_hidden(),
            )
            .child(
                text(layout.label())
                    .font(t.ty.small)
                    .color(t.c.text_secondary),
            )
    });
    let opens = destination(profile.link.as_deref());
    let player = profile.exe.as_deref().map(|exe| {
        let path = exe.to_string_lossy();
        let path = redact::line(&path);
        text(path.as_ref())
            .font(t.ty.code)
            .color(t.c.text_muted)
            .w_full()
            .truncate_middle()
            .help_when_truncated(path.as_ref())
    });
    let launch = col()
        .w(0.0)
        .grow(1.0)
        .gap(2.0)
        .child(
            text(opens.as_str())
                .font(t.ty.number)
                .color(t.c.text_primary)
                .w_full()
                .truncate()
                .help_when_truncated(opens.as_str()),
        )
        .child(
            row()
                .w_full()
                .gap(t.space.md)
                .center_y()
                .child(small_print(&pace(profile, s.config.rules.stagger_ms)))
                .children(arranged),
        )
        .children(player);

    let action = |name: &str, label: &str, picture: &'static Icon| {
        Button::new(label)
            .key(format!("{key}-{name}"))
            .icon(picture)
            .icon_only(true)
            .quiet()
            .small()
    };
    let actions = row()
        .gap(t.space.xs)
        .center_y()
        .child(
            Button::new("Launch")
                .key(format!("{key}-launch"))
                .icon(&icons::LAUNCH)
                .icon_only(narrow)
                .small()
                .on_press(move |s, tx| s.launch_profiles(&[id], false, tx)),
        )
        .child(
            action("queue", "Add to queue", &icons::QUEUE)
                .on_press(move |s, tx| s.launch_profiles(&[id], true, tx)),
        )
        .child(action("edit", "Edit", &icons::EDIT).on_press(move |s, _| edit_saved(s, id)))
        .child(
            action("duplicate", "Duplicate", &icons::DUPLICATE)
                .on_press(move |s, _| duplicate(s, id)),
        )
        .child(
            action("delete", "Delete", &icons::TRASH)
                .on_press(move |s, _| s.modal = Some(Modal::DeleteProfile(id))),
        );

    row()
        .key(key.as_str())
        .role("group")
        .label(profile.alias.as_str())
        .w_full()
        .px(t.space.lg)
        .py(t.space.md)
        .gap(t.space.md)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.c.border_subtle)
        .fill(if checked {
            t.c.bg_elevated
        } else {
            t.c.bg_surface
        })
        .motion(SPRING_SNAP)
        .transition(motion::fade())
        .child(check)
        .child(
            row()
                .w(0.0)
                .grow(1.0)
                .gap(t.space.lg)
                .items_start()
                .child(about)
                .child(launch),
        )
        .child(actions)
}

fn header(actions: Vec<El>) -> El {
    panel::page_header(
        "Profiles",
        "Launches you saved to start again with one click.",
        actions,
    )
}

fn create(label: &str) -> El {
    Button::new(label)
        .key("new-profile")
        .icon(&icons::PLUS)
        .primary()
        .on_press(|s, _| edit(s, Profile::default()))
}

fn empty() -> El {
    let t = theme();
    col()
        .key("profiles-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(t.space.lg)
        .gap(t.space.lg)
        .child(header(Vec::new()))
        .child(panel::empty_state(
            &icons::PROFILES,
            "No profiles yet",
            "A profile remembers what to open, in how many windows and how far apart they start. Make one for every launch you repeat.",
            vec![create("Create a profile")],
        ))
}

pub fn view(s: &Ui, _cx: &mut Cx<Ui>, room: Room, _layer: &mut Vec<El>) -> El {
    let t = theme();
    let profiles = &s.config.profiles;
    if profiles.is_empty() {
        return empty();
    }
    let rows = profiles
        .iter()
        .map(|profile| profile_row(s, profile, room.narrow()));
    let list = panel::surface()
        .key("profile-list")
        .clip_rounded(t.radius.card)
        .child(selection(s))
        .child(
            col()
                .w_full()
                .growth(GrowthSpec {
                    spring: SPRING_LAYOUT,
                    ..GrowthSpec::default()
                })
                .children(rows),
        );
    panel::page(
        "profiles-page",
        header(vec![create("New profile")]),
        vec![list],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, shows};
    use crate::backend::{LaunchOrder, UiCommand};
    use crate::scenes;
    use crate::state::Page;
    use crate::worker::WorkerEnd;
    use rune::{Key, Runtime};

    fn scene(name: &str) -> (Runtime<Ui>, WorkerEnd) {
        let fill = scenes::SCENES.iter().find(|(known, _)| *known == name);
        open(WIDE, fill.expect("a known scene").1)
    }

    fn says(rt: &Runtime<Ui>, words: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn orders(end: &WorkerEnd) -> Vec<LaunchOrder> {
        let order = |command| match command {
            UiCommand::Launch(order) => Some(order),
            _ => None,
        };
        sent(end).into_iter().filter_map(order).collect()
    }

    #[test]
    fn a_profile_launches_or_waits_in_the_queue() {
        let (mut rt, end) = scene("profiles");
        click(&mut rt, "profile-1-launch");
        let launched = orders(&end);
        assert_eq!(launched.len(), 1);
        assert_eq!(launched[0].plans.len(), 4);
        assert!(launched[0].tile && !launched[0].hold);
        click(&mut rt, "profile-2-queue");
        let queued = orders(&end);
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].plans.len(), 2);
        assert!(queued[0].hold);
    }

    #[test]
    fn checked_profiles_launch_together_in_list_order() {
        let (mut rt, end) = scene("profiles");
        assert!(says(&rt, "3 profiles") && !shows(&rt, "profiles-launch"));
        click(&mut rt, "profile-2-check");
        click(&mut rt, "profile-1-check");
        assert!(says(&rt, "2 selected, 6 windows"));
        click(&mut rt, "profiles-launch");
        let first: Vec<_> = orders(&end)
            .iter()
            .filter_map(|order| order.plans[0].label.clone())
            .collect();
        assert_eq!(first, ["Farm 1", "Trading 1"]);
        assert!(says(&rt, "3 profiles"));

        click(&mut rt, "profile-3-check");
        click(&mut rt, "profiles-check-all");
        assert!(says(&rt, "3 selected, 7 windows"));
        click(&mut rt, "profiles-check-all");
        assert!(says(&rt, "3 profiles"));
        click(&mut rt, "profile-3-check");
        click(&mut rt, "profiles-clear");
        assert!(says(&rt, "3 profiles") && sent(&end).is_empty());
    }

    #[test]
    fn a_copy_is_only_added_once_it_is_saved() {
        let (mut rt, end) = scene("profiles");
        click(&mut rt, "profile-1-duplicate");
        press(&mut rt, Key::Escape);
        assert!(sent(&end).is_empty());
        click(&mut rt, "profile-1-duplicate");
        click(&mut rt, "profile-save");
        assert!(shows(&rt, "profile-4"));
        rt.update(|s, _| {
            let [farm, .., copy] = &s.config.profiles[..] else {
                panic!("four profiles")
            };
            let expected = Profile {
                id: 4,
                alias: "Farm copy".into(),
                ..farm.clone()
            };
            assert_eq!(*copy, expected);
        });
    }

    #[test]
    fn editing_and_deleting_open_their_dialogs() {
        let (mut rt, end) = scene("profiles");
        click(&mut rt, "profile-2-edit");
        press(&mut rt, Key::Text(" alt".into()));
        press(&mut rt, Key::Enter);
        rt.update(|s, _| {
            let names: Vec<_> = s.config.profiles.iter().map(|p| p.alias.as_str()).collect();
            assert_eq!(names, ["Farm", "Trading alt", "Just open Roblox"]);
        });
        sent(&end);
        click(&mut rt, "profile-2-delete");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::DeleteProfile(2)))));
        assert!(sent(&end).is_empty(), "nothing goes before it is confirmed");
    }

    #[test]
    fn the_first_profile_starts_the_list() {
        let (mut rt, _end) = scene("profiles_empty");
        assert!(shows(&rt, "empty-state") && !shows(&rt, "profile-list"));
        click(&mut rt, "new-profile");
        press(&mut rt, Key::Text("Alt".into()));
        press(&mut rt, Key::Enter);
        assert!(!shows(&rt, "empty-state") && shows(&rt, "profile-1"));
    }

    #[test]
    fn a_new_profile_comes_into_view_below_a_long_list() {
        let (mut rt, _end) = open(MIN_SIZE, |s| {
            s.page = Page::Profiles;
            for n in 1..=12 {
                s.config.put_profile(Profile {
                    alias: format!("Alt {n}"),
                    ..Profile::default()
                });
            }
        });
        click(&mut rt, "new-profile");
        press(&mut rt, Key::Text("Newest".into()));
        press(&mut rt, Key::Enter);
        let [_, top, _, height] = rect(&rt, "profile-13");
        assert!(height > 0.0 && top + height <= MIN_SIZE.1);
    }

    #[test]
    fn server_codes_and_the_user_name_stay_off_the_screen() {
        let links = [
            "roblox://placeId=1&linkCode=SECRETCODE",
            "roblox://placeId=1&gameInstanceId=SECRETCODE",
            "roblox://placeId=1&accessCode=SECRETCODE",
            "roblox://navigation/share?linkCode=SECRETCODE",
        ];
        let (rt, _end) = open(WIDE, |s| {
            s.page = Page::Profiles;
            for link in links {
                s.config.put_profile(Profile {
                    alias: "Trading".into(),
                    link: Some(link.into()),
                    exe: Some(r"C:\Users\someone\RobloxPlayerBeta.exe".into()),
                    ..Profile::default()
                });
            }
        });
        let all = format!("{:?} {:?}", rt.elements(), rt.accessibility_json());
        assert!(all.contains("private server") && all.contains("RobloxPlayerBeta.exe"));
        assert!(!all.contains("SECRETCODE") && !all.contains("someone"));
    }

    #[test]
    fn long_words_never_push_the_buttons_out() {
        let long = "An uncommonly long name ".repeat(12);
        let (rt, _end) = open(MIN_SIZE, |s| {
            s.page = Page::Profiles;
            s.config.put_profile(Profile {
                alias: long.clone(),
                link: Some("roblox://placeId=1&linkCode=5".into()),
                exe: Some(format!("C:/{long}/RobloxPlayerBeta.exe").into()),
                tags: vec![long.clone(), "farm".into(), long.clone()],
                notes: long.clone(),
                ..Profile::default()
            });
        });
        let [left, _, width, _] = rect(&rt, "profile-list");
        assert!(left + width <= MIN_SIZE.0);
        for button in ["launch", "queue", "edit", "duplicate", "delete"] {
            let [x, _, w, _] = rect(&rt, &format!("profile-1-{button}"));
            assert!(w >= 28.0 && x + w <= left + width, "{button}");
        }
        for e in rt.elements() {
            let [x, _, w, _] = e.visible;
            assert!(x + w <= MIN_SIZE.0 + 0.5, "{}", e.path);
        }
    }

    #[test]
    fn the_pace_is_told_in_words() {
        for (windows, own, words) in [
            (1, Some(3500), "1 window"),
            (4, Some(3500), "4 windows, 3.5 seconds apart"),
            (2, Some(1000), "2 windows, 1 second apart"),
            (2, Some(0), "2 windows, no delay"),
            (2, None, "2 windows, 2 seconds apart (default)"),
        ] {
            let profile = Profile {
                windows,
                stagger_ms: own,
                ..Profile::default()
            };
            assert_eq!(pace(&profile, 2000), words);
        }
    }
}
