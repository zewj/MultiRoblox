//! Player path, look, behaviour, shortcuts and the settings file.

use super::Room;
use crate::components::panel;
use crate::state::Ui;
use rune::{Cx, El};

pub fn view(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "settings-page",
        panel::page_header("Settings", "", Vec::new()),
        Vec::new(),
    )
}
