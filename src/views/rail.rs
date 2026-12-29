//! The navigation on the left, with a pill that slides to the current page.

use super::Room;
use crate::state::Ui;
use crate::theme::theme;
use rune::{El, col};

pub fn view(_s: &Ui, room: Room) -> El {
    col()
        .key("rail")
        .w(room.rail)
        .h_full()
        .fill(theme().c.bg_rail)
}
