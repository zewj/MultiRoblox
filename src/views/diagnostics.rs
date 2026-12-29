//! Lock and process audit, the full log, and the diagnostics export.

use super::Room;
use crate::components::panel;
use crate::state::Ui;
use rune::{Cx, El};

pub fn view(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "diagnostics-page",
        panel::page_header("Diagnostics & logs", "", Vec::new()),
        Vec::new(),
    )
}
