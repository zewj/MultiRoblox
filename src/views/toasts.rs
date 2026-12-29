//! The message stack in the bottom right corner.

use super::Room;
use crate::state::Ui;
use rune::{El, col};

pub fn view(_s: &Ui, _room: Room) -> El {
    col().key("toasts")
}
