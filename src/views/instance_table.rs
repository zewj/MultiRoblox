//! The client table: header, rows and their quick actions.

use super::Room;
use crate::state::Ui;
use rune::{El, col};

pub fn view(_s: &Ui, _room: Room) -> El {
    col().key("client-table").w_full()
}
