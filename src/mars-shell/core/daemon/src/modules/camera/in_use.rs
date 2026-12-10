use std::path::Path;

use super::loopback_users::{Holder, Whose};
use super::snapshot::{CameraFacts, Snapshot};
use crate::util::viewers::Viewer;
use crate::util::viewers::pipewire_readers::Source;

const PIPEWIRE: &str = "pipewire";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Certainty {
    Early,
    Settled,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Use {
    pub viewer: Viewer,
    pub cameras: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct InUse {
    uses: Vec<Use>,
}

impl InUse {
    pub(super) async fn found(
        snapshot: &Snapshot,
        holders: &[Holder],
        mars_own: &[u32],
        certainty: Certainty,
    ) -> InUse {
        let mut in_use = InUse::default();
        for camera in snapshot.read_cameras() {
            for viewer in viewers_of(camera, holders, mars_own, certainty).await {
                in_use.add(viewer, &camera.key);
            }
        }
        in_use
    }

    fn add(&mut self, viewer: Viewer, camera: &str) {
        let known = self
            .uses
            .iter_mut()
            .find(|known| known.viewer.key == viewer.key);
        let Some(known) = known else {
            self.uses.push(Use {
                viewer,
                cameras: vec![camera.to_string()],
            });
            return;
        };
        if !known.cameras.iter().any(|other| other == camera) {
            known.cameras.push(camera.to_string());
        }
    }

    #[must_use]
    pub(super) fn uses(&self) -> &[Use] {
        &self.uses
    }

    #[must_use]
    pub(super) fn names_on(&self, camera: &str) -> Vec<String> {
        self.uses
            .iter()
            .filter(|known| known.cameras.iter().any(|on| on == camera))
            .filter_map(|known| known.viewer.name.clone())
            .collect()
    }
}

async fn viewers_of(
    camera: &CameraFacts,
    holders: &[Holder],
    mars_own: &[u32],
    certainty: Certainty,
) -> Vec<Viewer> {
    let mut viewers = Vec::new();
    for &pid in camera.previewers.as_deref().unwrap_or_default() {
        if !mars_own.contains(&pid) {
            viewers.push(
                Viewer::of_process(pid)
                    .await
                    .unwrap_or_else(Viewer::unknown),
            );
        }
    }
    let streams = camera.streams();
    if streams == 0 {
        return viewers;
    }
    let mut named = 0;
    for holder in holders
        .iter()
        .filter(|holder| holder.device == camera.device)
    {
        let through = through(holder).await;
        let nobody_reads_through_it = holder.program == PIPEWIRE && through.is_empty();
        if !nobody_reads_through_it {
            named += 1;
        }
        viewers.extend(through);
    }
    let previews_are_told_apart = camera.previewers.is_some();
    if streams > named && certainty == Certainty::Settled && previews_are_told_apart {
        viewers.push(Viewer::unknown());
    }
    viewers
}

async fn through(holder: &Holder) -> Vec<Viewer> {
    if holder.whose == Whose::CoresOwnCapture {
        return Vec::new();
    }
    if holder.program == PIPEWIRE {
        return reading_by_pipewire(&holder.device).await;
    }
    let viewer = Viewer::of_process(holder.pid)
        .await
        .unwrap_or_else(|| Viewer::named(holder.program.clone(), None));
    vec![viewer]
}

async fn reading_by_pipewire(device: &Path) -> Vec<Viewer> {
    Viewer::all_reading(&Source::Camera(device.to_path_buf())).await
}
