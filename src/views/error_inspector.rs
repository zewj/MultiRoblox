//! One error in full: what happened, the likely cause, the raw code and what to do.

use super::Room;
use crate::components::modal::Dialog;
use crate::error::ErrorInfo;
use crate::state::Ui;
use rune::El;

pub fn view(_s: &Ui, _error: &ErrorInfo, room: Room) -> El {
    Dialog {
        key: "error-inspector",
        title: "Error".into(),
        width: 480.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}
