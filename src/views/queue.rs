//! Launch rules, the live queue and window tiling.

use super::Room;
use crate::components::panel;
use crate::config::Rules;
use crate::state::Ui;
use rune::{Cx, El};
use rune_kit::NumberFieldState;

/// What is typed into the number fields, which may not be a valid rule yet.
pub struct RulesForm {
    pub stagger_ms: NumberFieldState,
}

impl From<&Rules> for RulesForm {
    fn from(rules: &Rules) -> Self {
        Self {
            stagger_ms: NumberFieldState::new(Some(rules.stagger_ms as f64)),
        }
    }
}

pub fn view(_s: &Ui, _cx: &mut Cx<Ui>, _room: Room, _layer: &mut Vec<El>) -> El {
    panel::page(
        "queue-page",
        panel::page_header("Queue & rules", "", Vec::new()),
        Vec::new(),
    )
}
