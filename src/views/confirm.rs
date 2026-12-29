//! The questions asked before something that can't be undone.

use super::Room;
use crate::components::modal::Dialog;
use crate::config::ProfileId;
use crate::state::Ui;
use rune::El;

fn ask(key: &'static str, title: &str, room: Room) -> El {
    Dialog {
        key,
        title: title.into(),
        width: 420.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}

pub fn kill_all(_s: &Ui, room: Room) -> El {
    ask("confirm-kill-all", "End every Roblox client?", room)
}

pub fn reset_settings(_s: &Ui, room: Room) -> El {
    ask("confirm-reset", "Reset settings to their defaults?", room)
}

pub fn delete_profile(_s: &Ui, _id: ProfileId, room: Room) -> El {
    ask("confirm-delete-profile", "Delete this profile?", room)
}
