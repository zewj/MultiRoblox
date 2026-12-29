//! The log drawer under every page.

use super::Room;
use crate::state::Ui;
use rune::{Cx, El, col};

/// Puts the drawer under `page`, or over it when it is at full height.
pub fn wrap(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, page: El) -> El {
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .child(page.grow(1.0).min_h(0.0))
}
