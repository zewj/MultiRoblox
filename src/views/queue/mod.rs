//! Launch rules, the live queue and window tiling.

mod live;
mod progress;
mod rules;
mod tiling;

pub use rules::RulesForm;

use super::Room;
use crate::components::panel;
use crate::state::Ui;
use crate::theme::theme;
use rune::{Cx, El, col};

pub fn view(s: &Ui, _cx: &mut Cx<Ui>, room: Room, _layer: &mut Vec<El>) -> El {
    let header = panel::page_header(
        "Queue & rules",
        "Follow clients as they start, and decide how they are started, stopped and arranged.",
        Vec::new(),
    );
    let pair = col().w_full().gap(theme().space.lg);
    let pair = if room.narrow() {
        pair
    } else {
        pair.equal_columns(2)
    };
    panel::page(
        "queue-page",
        header,
        vec![
            live::card(s, room),
            pair.child(rules::launching(s))
                .child(rules::auto_restart(s)),
            tiling::card(s),
        ],
    )
}
