//! The launch dialog: what to open, how many windows and how far apart.

use super::Room;
use crate::components::modal::Dialog;
use crate::config::Config;
use crate::state::Ui;
use rune::El;

pub struct LaunchForm {}

impl LaunchForm {
    pub fn new(_config: &Config) -> Self {
        Self {}
    }
}

pub fn view(_s: &Ui, _form: &LaunchForm, room: Room, _layer: &mut Vec<El>) -> El {
    Dialog {
        key: "launch-dialog",
        title: "Launch Roblox".into(),
        width: 520.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}
