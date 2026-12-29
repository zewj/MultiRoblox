//! Saved launches: list, launch, queue, duplicate, delete.

use super::Room;
use crate::components::panel;
use crate::state::Ui;
use rune::{Cx, El};

pub fn view(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "profiles-page",
        panel::page_header("Profiles", "", Vec::new()),
        Vec::new(),
    )
}
