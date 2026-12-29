//! The four summary cards above the client table.

use super::Room;
use crate::state::Ui;
use rune::{El, row};

pub fn view(_s: &Ui, _room: Room) -> El {
    row().key("summary").w_full()
}
