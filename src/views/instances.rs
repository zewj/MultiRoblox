//! The default page: summary cards, toolbar, client table and bulk actions.

use super::Room;
use crate::components::panel;
use crate::state::Ui;
use rune::{Cx, El};

pub fn view(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "instances-page",
        panel::page_header("Instances", "", Vec::new()),
        Vec::new(),
    )
}
