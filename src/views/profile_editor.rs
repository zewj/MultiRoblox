//! The dialog that creates and edits a launch profile.

use super::Room;
use crate::components::modal::Dialog;
use crate::config::Profile;
use crate::state::Ui;
use rune::El;

pub struct ProfileForm {
    /// Keeps its id, so saving replaces it. A new or copied profile has none.
    pub profile: Profile,
}

impl ProfileForm {
    pub fn new(profile: Profile) -> Self {
        Self { profile }
    }
}

pub fn view(_s: &Ui, _form: &ProfileForm, room: Room, _layer: &mut Vec<El>) -> El {
    Dialog {
        key: "profile-dialog",
        title: "Profile".into(),
        width: 560.0,
        body: Vec::new(),
        buttons: Vec::new(),
    }
    .build((room.width, room.height))
}
