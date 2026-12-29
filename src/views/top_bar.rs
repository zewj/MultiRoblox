//! Brand, system status and the actions that work from every page.

use super::Room;
use crate::state::Ui;
use crate::theme::theme;
use rune::{El, row};

pub fn view(_s: &Ui, _room: Room) -> El {
    row()
        .key("top-bar")
        .w_full()
        .h(52.0)
        .fill(theme().c.bg_surface)
}
