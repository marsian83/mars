use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a field of the bus dict the shell reads"
)]
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Call {
    pub id: String,
    pub chat: String,
    pub name: String,
    pub picture: String,
    pub state: String,
    pub incoming: bool,
    pub video: bool,
    pub muted: bool,
    pub silent: bool,
    pub since: i64,
    pub camera: bool,
    pub their_video: bool,
    pub video_in: String,
    pub video_out: String,
    pub turned: u8,
    pub camera_note: String,
    pub sharing: bool,
    pub group: bool,
    pub people: Vec<(String, String, String, bool, String)>,
    pub hand: bool,
    pub pictures: Vec<(String, String, u8)>,
}

impl Call {
    pub(super) fn dict(self) -> HashMap<String, OwnedValue> {
        let fields: [(&str, Value); 21] = [
            ("id", self.id.into()),
            ("chat", self.chat.into()),
            ("name", self.name.into()),
            ("picture", self.picture.into()),
            ("state", self.state.into()),
            ("incoming", self.incoming.into()),
            ("video", self.video.into()),
            ("muted", self.muted.into()),
            ("silent", self.silent.into()),
            ("since", self.since.into()),
            ("camera", self.camera.into()),
            ("their_video", self.their_video.into()),
            ("video_in", self.video_in.into()),
            ("video_out", self.video_out.into()),
            ("turned", self.turned.into()),
            ("camera_note", self.camera_note.into()),
            ("sharing", self.sharing.into()),
            ("group", self.group.into()),
            ("people", self.people.into()),
            ("hand", self.hand.into()),
            ("pictures", self.pictures.into()),
        ];
        fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_string(), value.try_into_owned().ok()?)))
            .collect()
    }
}
