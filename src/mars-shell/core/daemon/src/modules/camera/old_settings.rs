use super::choice::Choice;
use super::commands;
use super::control::{self, ControlError};
use super::requests::Asked;
use super::runner::Runner;
use super::snapshot::CameraFacts;
use crate::modules::theme::settings_file::{
    CAMERA_EACH, CAMERA_EFFECTS, CAMERA_FPS, CAMERA_MIRROR, CAMERA_PRESET, CAMERA_SELECTED,
    CAMERA_VALUES, Entry,
};

const FLAT_KEYS: [&str; 5] = [
    CAMERA_PRESET,
    CAMERA_FPS,
    CAMERA_VALUES,
    CAMERA_MIRROR,
    CAMERA_EFFECTS,
];

fn selected_forgotten() -> (String, Entry) {
    (CAMERA_SELECTED.to_string(), Entry::Absent)
}

impl Runner {
    pub(super) async fn old_settings_moved(&mut self) {
        let mut entries = self.selected_moved();
        entries.extend(self.flat_moved());
        self.old_settings_written(entries).await;
    }

    async fn old_settings_written(&mut self, entries: Vec<(String, Entry)>) {
        if entries.is_empty() {
            return;
        }
        if let Err(error) = self
            .written(vec![commands::camera_table_write(entries)])
            .await
        {
            log::warn!("camera: moving the old camera settings: {}", error.msg);
        }
    }

    fn selected_moved(&mut self) -> Vec<(String, Entry)> {
        if self.old_selection_asked {
            return Vec::new();
        }
        let Some(stored) = self.setting.selected.clone() else {
            return Vec::new();
        };
        if self.snapshot.camera(&stored).is_none() {
            return Vec::new();
        }
        if self.snapshot.selected.as_deref() == Some(stored.as_str()) {
            return vec![selected_forgotten()];
        }
        self.old_selection_asked = true;
        let request = control::select_request(&stored);
        self.requests.ask(Asked::OldSelection(stored), request);
        Vec::new()
    }

    pub(super) async fn old_selection_answered(
        &mut self,
        camera: String,
        answer: Result<(), ControlError>,
    ) {
        self.old_selection_asked = false;
        if let Err(error) = answer {
            log::warn!("camera: selecting {camera}, as chosen before: {error}");
            return;
        }
        self.selected_by_service(camera);
        self.old_settings_written(vec![selected_forgotten()]).await;
    }

    fn flat_moved_to(&self) -> Option<&CameraFacts> {
        self.snapshot
            .builtin()
            .or_else(|| self.snapshot.selected_camera())
            .or_else(|| self.snapshot.cameras.first())
    }

    fn flat_moved(&self) -> Vec<(String, Entry)> {
        if self.setting.flat.is_empty() {
            return Vec::new();
        }
        let Some(camera) = self.flat_moved_to() else {
            return Vec::new();
        };
        let mut entries: Vec<(String, Entry)> = FLAT_KEYS
            .into_iter()
            .map(|key| (key.to_string(), Entry::Absent))
            .collect();
        if !self.setting.cameras.contains_key(&camera.key) {
            let mut cameras: Vec<(String, Entry)> = self
                .setting
                .cameras
                .iter()
                .map(|(camera, stored)| (camera.clone(), Choice::from_setting(stored).entry()))
                .collect();
            let moved = Choice::from_setting(&self.setting.flat).entry();
            cameras.push((camera.key.clone(), moved));
            entries.push((CAMERA_EACH.to_string(), Entry::Table(cameras)));
        }
        entries
    }
}
