//! Everything known about one client, and its name to change.

use super::Room;
use crate::backend::InstanceView;
use crate::components::modal::Dialog;
use crate::instance::InstanceId;
use crate::state::Ui;
use rune::{El, TextEdit};

pub struct Inspection {
    pub id: InstanceId,
    pub name: TextEdit,
}

impl Inspection {
    pub fn new(client: &InstanceView) -> Self {
        Self {
            id: client.id,
            name: TextEdit::new(client.label.as_str()),
        }
    }
}

pub fn view(_s: &Ui, _open: &Inspection, room: Room) -> El {
    Dialog {
        key: "inspector",
        title: "Client".into(),
        width: 520.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}
