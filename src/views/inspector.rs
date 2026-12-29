//! Everything known about one client.

use super::Room;
use crate::components::modal::Dialog;
use crate::instance::InstanceId;
use crate::state::Ui;
use rune::El;

pub fn view(_s: &Ui, _id: InstanceId, room: Room) -> El {
    Dialog {
        key: "inspector",
        title: "Client".into(),
        width: 520.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}
