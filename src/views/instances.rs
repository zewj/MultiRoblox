//! The default page: summary cards, toolbar, client table and bulk actions.

use super::{CLIENT_SEARCH, Room, instance_table, kpi};
use crate::components::form::{self, Choice};
use crate::components::{Button, icons};
use crate::config::Density;
use crate::rows::{Filter, SortKey};
use crate::state::{Drawer, Page, Ui};
use crate::theme::theme;
use rune::{Cx, El, col, row};

/// The page's width from which the toolbar fits on one line.
const ONE_LINE: f32 = 950.0;
/// The other controls in the toolbar are this tall.
const CONTROL: f32 = 30.0;

pub fn view(s: &Ui, cx: &mut Cx<Ui>, room: Room, layer: &mut Vec<El>) -> El {
    let t = theme();
    let still = s.config.interface.reduce_motion || cx.system_reduced_motion();
    // With no clients at all there is nothing to search, filter or sort.
    let nothing = s.ready && s.rows.all().is_empty();
    // An open log drawer leaves a low window no room for both the summary and the clients.
    let cramped = s.drawer != Drawer::Closed && room.height < 720.0;
    col()
        .key("instances-page")
        .role("region")
        .label(Page::Instances.label())
        .w_full()
        .padding(t.space.lg)
        .gap(t.space.md)
        .children((!cramped).then(|| kpi::view(s, room, still)))
        .children((!nothing).then(|| toolbar(s, room, layer)))
        .child(instance_table::view(s, room))
}

fn toolbar(s: &Ui, room: Room, layer: &mut Vec<El>) -> El {
    let t = theme();
    let one_line = room.content() >= ONE_LINE;
    let search = form::search(
        CLIENT_SEARCH,
        "Search clients",
        &s.rows.search,
        |s| &mut s.rows.search,
        |s, _| s.rows.update(),
    )
    .description("Looks at the name, PID, state and place");
    let search = row()
        .key("search")
        .grow(1.0)
        .flex_basis(200.0)
        .child(search);
    let search = if one_line {
        search.max_w(320.0)
    } else {
        search
    };
    let filters = Filter::ALL.map(|filter| {
        let choice = Choice::new(filter.label());
        if s.ready {
            choice.count(s.rows.count(filter))
        } else {
            choice
        }
    });
    let chosen = Filter::ALL
        .iter()
        .position(|filter| *filter == s.rows.filter())
        .unwrap_or(0);
    let filters = form::choices(
        "client-filter",
        "Filter by state",
        &filters,
        chosen,
        |s, picked, _| s.rows.set_filter(Filter::ALL[picked]),
    );
    let order = row()
        .key("order")
        .gap(t.space.xs)
        .center_y()
        .child(sorting(s, layer))
        .child(direction(s))
        .child(density(s));
    let bar = row()
        .key("toolbar")
        .role("toolbar")
        .label("Search, filter and sort")
        .w_full()
        .flex_wrap()
        .gap(t.space.sm)
        .center_y()
        .child(search);
    if one_line {
        bar.child(filters)
            .child(row().grow(1.0).justify_end().child(order))
    } else {
        bar.child(order).child(filters)
    }
}

fn sort_words(by: SortKey) -> &'static str {
    match by {
        SortKey::Added => "In order added",
        SortKey::Name => "By name",
        SortKey::Pid => "By PID",
        SortKey::State => "By state",
        SortKey::Place => "By place",
        SortKey::Uptime => "By uptime",
        SortKey::Memory => "By memory",
    }
}

fn sorting(s: &Ui, layer: &mut Vec<El>) -> El {
    let names = SortKey::ALL.map(sort_words);
    let current = s.rows.sort().by;
    form::select(
        s,
        "client-sort",
        "Sort clients",
        &names,
        sort_words(current),
        layer,
        move |s, name, _| {
            let picked = SortKey::ALL.into_iter().find(|by| sort_words(*by) == name);
            // Choosing the same column again must not turn it around.
            if let Some(by) = picked.filter(|by| *by != current) {
                s.rows.sort_by(by);
            }
        },
    )
    .w(144.0)
}

fn direction(s: &Ui) -> El {
    let sort = s.rows.sort();
    let (picture, label) = if sort.descending {
        (&icons::SORT_DOWN, "Sort ascending")
    } else {
        (&icons::SORT_UP, "Sort descending")
    };
    Button::new(label)
        .key("sort-direction")
        .icon(picture)
        .icon_only(true)
        .on_press(move |s, _| s.rows.sort_by(sort.by))
        .size(CONTROL, CONTROL)
}

fn density(s: &Ui) -> El {
    let (other, picture, label) = match s.config.interface.density {
        Density::Compact => (
            Density::Comfortable,
            &icons::ROWS_COMFORTABLE,
            "Use comfortable rows",
        ),
        Density::Comfortable => (Density::Compact, &icons::ROWS_COMPACT, "Use compact rows"),
    };
    Button::new(label)
        .key("density")
        .icon(picture)
        .icon_only(true)
        .on_press(move |s, tx| s.change(|config| config.interface.density = other, tx))
        .size(CONTROL, CONTROL)
}

#[cfg(test)]
mod tests {
    use super::super::instance_table::tests::{order, says};
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::backend::UiCommand;
    use crate::scenes::{SCENES, instances_populated};
    use rune::{Key, Runtime};

    fn search_for(rt: &mut Runtime<Ui>, words: &str) {
        click(rt, CLIENT_SEARCH);
        for letter in words.chars() {
            press(rt, Key::Text(letter.to_string()));
        }
    }

    #[test]
    fn search_and_filter_narrow_the_list_together() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        search_for(&mut rt, "farm");
        assert_eq!(order(&rt), [4, 5]);
        click(&mut rt, "segment4");
        assert_eq!(order(&rt), [5], "failed ones only");
        click(&mut rt, "segment1");
        assert!(order(&rt).is_empty());
        assert!(says(&rt, "The search and filter hide 6 clients."));
        click(&mut rt, "show-all-clients");
        assert_eq!(order(&rt).len(), 6);
        assert_eq!(rt.state.rows.search.text, "");
    }

    #[test]
    fn the_search_has_a_button_that_empties_it() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        search_for(&mut rt, "farm");
        assert_eq!(order(&rt), [4, 5]);
        rt.click_by_role("button", "Clear the search");
        settle(&mut rt);
        assert_eq!(rt.state.rows.search.text, "");
        assert_eq!(order(&rt).len(), 6);
        press(&mut rt, Key::Text("m".into()));
        assert_eq!(rt.state.rows.search.text, "m", "typing goes on");
    }

    #[test]
    fn escape_in_the_search_closes_what_is_open_first() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        rt.update(|s, _| {
            s.drawer = Drawer::Open;
            s.toggle_row(1);
        });
        search_for(&mut rt, "main");
        press(&mut rt, Key::Escape);
        assert!(rt.state.rows.checked().is_empty());
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.drawer, Drawer::Closed);
        assert!(rt.state.rows.search.focused);
        press(&mut rt, Key::Escape);
        assert!(!rt.state.rows.search.focused);
        assert_eq!(rt.state.rows.search.text, "main");
    }

    #[test]
    fn no_match_names_what_is_hiding_the_clients() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        search_for(&mut rt, "zzz");
        assert!(says(&rt, "The search hides 6 clients."));
        assert_eq!(rt.a11y_audit(), []);
        click(&mut rt, "show-all-clients");
        rt.update(|s, _| {
            s.rows.search = rune::TextEdit::new("main");
            s.rows.set_filter(Filter::All);
        });
        settle(&mut rt);
        assert_eq!(order(&rt), [1]);
    }

    #[test]
    fn the_sort_menu_and_its_direction_work() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        click(&mut rt, "sort-direction");
        assert_eq!(order(&rt), [6, 5, 4, 3, 2, 1]);
        click(&mut rt, "client-sort-trigger");
        assert_eq!(rt.state.open_menu, Some("client-sort"));
        rt.click_by_role("option", "By name");
        settle(&mut rt);
        assert_eq!(order(&rt), [4, 5, 1, 3, 6, 2]);
        assert_eq!(rt.state.open_menu, None);

        // The same choice again keeps the direction.
        click(&mut rt, "client-sort-trigger");
        rt.click_by_role("option", "By name");
        settle(&mut rt);
        assert_eq!(order(&rt), [4, 5, 1, 3, 6, 2]);
    }

    #[test]
    fn density_changes_the_rows_and_is_saved() {
        let (mut rt, end) = open(WIDE, instances_populated);
        assert_eq!(rect(&rt, "client-1")[3], 42.0);
        click(&mut rt, "density");
        assert_eq!(rect(&rt, "client-1")[3], 32.0);
        let saved = sent(&end);
        let [UiCommand::Configure(config)] = &saved[..] else {
            panic!("{saved:?}");
        };
        assert_eq!(config.interface.density, Density::Compact);
    }

    #[test]
    fn the_toolbar_takes_two_lines_when_it_has_to() {
        let tops = |size| {
            let (rt, _end) = open(size, instances_populated);
            (
                rect(&rt, CLIENT_SEARCH)[1],
                rect(&rt, "client-filter")[1],
                rect(&rt, CLIENT_SEARCH)[2],
            )
        };
        let (search, filter, _) = tops(WIDE);
        assert!((search - filter).abs() < 2.0);
        for size in [MIN_SIZE, (1000.0, 640.0), (1100.0, 700.0)] {
            let (search, filter, width) = tops(size);
            assert!(filter > search + 20.0, "{size:?}");
            assert!(width >= 180.0, "{size:?}: {width}");
        }
    }

    #[test]
    fn an_empty_list_has_no_toolbar() {
        let (_, empty) = SCENES
            .iter()
            .find(|(name, _)| *name == "empty_state")
            .unwrap();
        let (rt, _end) = open(WIDE, empty);
        assert!(shows(&rt, "summary") && !shows(&rt, "toolbar"));
    }

    #[test]
    fn the_summary_makes_room_for_the_log_in_a_low_window() {
        let drawer = |size| {
            let (rt, _end) = open(size, |s| {
                instances_populated(s);
                s.drawer = Drawer::Open;
            });
            shows(&rt, "summary")
        };
        assert!(drawer(WIDE));
        assert!(!drawer(MIN_SIZE));
    }
}
