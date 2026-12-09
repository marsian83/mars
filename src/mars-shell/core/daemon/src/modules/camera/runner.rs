use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task;
use tokio::time::Instant;

use super::capture_folder::CaptureFolder;
use super::capturing;
use super::choice::Choice;
use super::clip::Clip;
use super::commands;
use super::control::{self, ControlError, ControlWatch};
use super::finishing::Finishing;
use super::knob::{self, FPS_CHOICES};
use super::loopback_users::{self, Holder};
use super::presets::{NATURAL, Preset, Presets};
use super::requests::{Answered, Asked, Requests};
use super::snapshot::{self, CameraFacts, Engine, Heard, Snapshot};
use super::usage::{Sample, Usage};
use crate::module::Ctx;
use crate::modules::hypr;
use crate::modules::theme::settings_file::CameraSetting;
use crate::modules::theme::trial::SettingsFiles;
use crate::util;

pub(super) const TOPIC: &str = "camera";
const SAMPLE_EVERY: Duration = Duration::from_secs(2);
const BLOCKED_NOTICE_KEY: &str = "mars-camera-blocked";

pub(super) struct Runner {
    pub(super) ctx: Ctx,
    pub(super) files: SettingsFiles,
    root: PathBuf,
    pub(super) setting: CameraSetting,
    pub(super) presets: Presets,
    pub(super) snapshot: Snapshot,
    service: bool,
    pub(super) requests: Requests,
    pushed: BTreeSet<String>,
    pub(super) captures: CaptureFolder,
    pub(super) clip: Option<Clip>,
    pub(super) finishing: Finishing,
    pub(super) old_selection_asked: bool,
    followed: bool,
    apps: BTreeMap<PathBuf, Vec<String>>,
    usage: Option<Usage>,
    last_sample: Option<Sample>,
    next_sample_at: Option<Instant>,
}

#[derive(Default)]
struct Look {
    sample: Option<Sample>,
    holders: Vec<Holder>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Runner> {
        let files = SettingsFiles::of(&ctx.opts.dir);
        let read = files.clone();
        let setting = task::spawn_blocking(move || read.in_effect_or_default().camera).await?;
        let root = util::system_root();
        let mut runner = Runner {
            ctx,
            files,
            requests: Requests::new(control::socket_path(&root)),
            root,
            setting: CameraSetting::default(),
            presets: Presets::default(),
            snapshot: Snapshot::default(),
            service: false,
            pushed: BTreeSet::new(),
            captures: CaptureFolder::of_user(),
            clip: None,
            finishing: Finishing::default(),
            old_selection_asked: false,
            followed: false,
            apps: BTreeMap::new(),
            usage: None,
            last_sample: None,
            next_sample_at: None,
        };
        runner.take_setting(setting);
        if runner.ctx.acting().is_ok() {
            runner.unfinished_clips_removed().await?;
        }
        Ok(runner)
    }

    async fn unfinished_clips_removed(&self) -> anyhow::Result<()> {
        let captures = self.captures.clone();
        if let Err(error) = task::spawn_blocking(move || captures.unfinished_removed()).await? {
            log::warn!("camera: {error}");
        }
        Ok(())
    }

    pub(super) fn take_setting(&mut self, setting: CameraSetting) {
        self.presets = Presets::from_setting(&setting);
        self.setting = setting;
    }

    #[must_use]
    pub(super) fn selected(&self) -> Option<&CameraFacts> {
        self.snapshot.selected_camera()
    }

    fn live_selected(&self) -> Option<&CameraFacts> {
        self.selected()
            .filter(|camera| camera.live && !self.snapshot.off)
    }

    fn sampled_camera(&self) -> Option<&CameraFacts> {
        self.live_selected().filter(|_| self.followed)
    }

    #[must_use]
    pub(super) fn choice_of(&self, camera: &str) -> Choice {
        self.setting
            .cameras
            .get(camera)
            .map(Choice::from_setting)
            .unwrap_or_default()
    }

    fn selected_choice(&self) -> Choice {
        self.selected()
            .map(|camera| self.choice_of(&camera.key))
            .unwrap_or_default()
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut control = ControlWatch::new(&self.root);
        let mut followed = self
            .ctx
            .hub
            .subscribed(TOPIC)
            .expect("the module declares its topic before it runs");
        self.followed = *followed.borrow_and_update();
        self.looked_again().await?;
        loop {
            tokio::select! {
                cmd = self.ctx.cmd() => self.command(cmd).await,
                heard = control.heard() => self.heard(heard).await?,
                answered = self.requests.answered() => self.request_answered(answered).await,
                () = self.finishing.one_answered() => {}
                changed = followed.changed() => {
                    changed?;
                    self.followed = *followed.borrow_and_update();
                    self.looked_again().await?;
                }
                () = util::sleep_until(self.next_sample_at) => self.sampled().await?,
                exit = capturing::clip_exit(self.clip.as_mut()) => self.clip_ended_itself(exit).await,
            }
        }
    }

    async fn heard(&mut self, heard: Heard) -> anyhow::Result<()> {
        match heard {
            Heard::Snapshot(snapshot) => {
                self.snapshot = snapshot;
                self.service = true;
                self.pushed
                    .retain(|camera| self.snapshot.camera(camera).is_some());
                if self.ctx.acting().is_ok() {
                    self.old_settings_moved().await;
                    self.choices_pushed();
                }
            }
            Heard::Blocked(camera) => {
                if self.ctx.acting().is_ok() {
                    self.blocked_noticed(&camera);
                }
                return Ok(());
            }
            Heard::Gone => {
                self.snapshot = Snapshot::default();
                self.service = false;
                self.pushed.clear();
            }
        }
        self.clip_dropped_unless_watched().await;
        self.looked_again().await
    }

    fn blocked_noticed(&self, camera: &str) {
        let several = self.snapshot.cameras.len() > 1;
        let body = match self.snapshot.camera(camera) {
            Some(opened) if several => {
                format!(
                    "An app opened {}. Press the camera key to turn it on.",
                    opened.name
                )
            }
            _ => "Press the camera key to turn it on.".to_string(),
        };
        self.ctx.hub.tell(
            "notify",
            "notify.post",
            json!({"app": "Camera", "summary": "Camera is off", "body": body,
                   "icon": "camera-disabled-symbolic", "key": BLOCKED_NOTICE_KEY}),
        );
    }

    fn choices_pushed(&mut self) {
        let unpushed: Vec<String> = self
            .snapshot
            .cameras
            .iter()
            .map(|camera| camera.key.clone())
            .filter(|camera| !self.pushed.contains(camera) && !self.requests.is_pushing(camera))
            .collect();
        for camera in unpushed {
            self.choice_pushed(&camera);
        }
    }

    pub(super) fn choice_pushed(&mut self, camera: &str) {
        let Some(stored) = self.setting.cameras.get(camera) else {
            self.pushed.insert(camera.to_string());
            return;
        };
        let request = Choice::from_setting(stored).set_request(camera);
        self.requests.push(camera, request);
    }

    async fn request_answered(&mut self, answered: Answered) {
        let Answered { asked, answer } = answered;
        match asked {
            Asked::Push(camera) => self.push_answered(&camera, answer.map(drop)),
            Asked::OldSelection(camera) => {
                self.old_selection_answered(camera, answer.map(drop)).await;
            }
            Asked::Select { camera, reply } => {
                if answer.is_ok() {
                    self.selected_by_service(camera);
                }
                let selected = answer.map(|_| json!({}));
                reply.send(selected.map_err(|error| commands::refusal(&error)));
            }
            Asked::Switch { reply } => {
                let off = answer.map(|said| json!({"off": said == snapshot::FLAG_SET}));
                reply.send(off.map_err(|error| commands::refusal(&error)));
            }
        }
    }

    fn push_answered(&mut self, camera: &str, answer: Result<(), ControlError>) {
        let again = self.requests.push_finished(camera);
        match answer {
            Ok(()) if self.snapshot.camera(camera).is_some() => {
                self.pushed.insert(camera.to_string());
            }
            Ok(()) => {}
            Err(error) => {
                log::warn!("camera: {camera}: {error}");
                self.pushed.remove(camera);
            }
        }
        if again {
            self.choice_pushed(camera);
        }
    }

    pub(super) fn selected_by_service(&mut self, camera: String) {
        if self.snapshot.camera(&camera).is_some() {
            self.snapshot.selected = Some(camera);
            self.publish();
        }
    }

    async fn looked_again(&mut self) -> anyhow::Result<()> {
        let look = self.looked().await?;
        let sampled_camera = self
            .last_sample
            .as_ref()
            .map(|sample| sample.camera.as_str());
        let live_camera = self.sampled_camera().map(|camera| camera.key.as_str());
        if sampled_camera != live_camera {
            self.next_sample_at = look.sample.as_ref().map(|_| Instant::now() + SAMPLE_EVERY);
            self.last_sample = look.sample;
            self.usage = None;
        }
        self.apps = self.app_names(look.holders).await?;
        self.publish();
        Ok(())
    }

    async fn sampled(&mut self) -> anyhow::Result<()> {
        let look = self.looked().await?;
        self.usage = match (&look.sample, &self.last_sample) {
            (Some(now), Some(earlier)) if now.camera == earlier.camera => {
                Some(now.usage_since(earlier))
            }
            _ => None,
        };
        self.next_sample_at = look.sample.as_ref().map(|_| Instant::now() + SAMPLE_EVERY);
        self.last_sample = look.sample;
        self.apps = self.app_names(look.holders).await?;
        self.publish();
        Ok(())
    }

    async fn looked(&self) -> anyhow::Result<Look> {
        if self.snapshot.cameras.is_empty() || !self.followed {
            return Ok(Look::default());
        }
        let root = self.root.clone();
        let devices: Vec<PathBuf> = self
            .snapshot
            .cameras
            .iter()
            .map(|camera| camera.device.clone())
            .collect();
        let mut own_captures = self.finishing.pids().to_vec();
        own_captures.extend(self.clip.as_ref().and_then(Clip::pid));
        let live = self.sampled_camera().map(|camera| camera.key.clone());
        let look = task::spawn_blocking(move || Look {
            holders: loopback_users::holders(&root, &devices, &own_captures),
            sample: live.map(|camera| Sample::taken(&root, camera)),
        });
        Ok(look.await?)
    }

    async fn app_names(
        &self,
        holders: Vec<Holder>,
    ) -> anyhow::Result<BTreeMap<PathBuf, Vec<String>>> {
        if holders.is_empty() {
            return Ok(BTreeMap::new());
        }
        let windows = match hypr::query("clients").await {
            Ok(Value::Array(windows)) => windows,
            Ok(_) | Err(_) => Vec::new(),
        };
        let names = task::spawn_blocking(move || loopback_users::app_names(&holders, &windows));
        Ok(names.await?)
    }

    fn shown_preset(&self, choice: &Choice) -> (Option<String>, bool) {
        let chosen = choice.preset.as_deref().unwrap_or(NATURAL);
        if let Some(preset) = self.presets.named(chosen) {
            let edited = preset.picture != choice.picture;
            return (Some(preset.name), edited);
        }
        let matching = self
            .presets
            .arranged()
            .into_iter()
            .find(|preset| preset.picture == choice.picture);
        match matching {
            Some(preset) => (Some(preset.name), false),
            None => (None, true),
        }
    }

    fn cameras_json(&self) -> Vec<Value> {
        self.snapshot
            .cameras
            .iter()
            .map(|camera| {
                let apps = self.apps.get(&camera.device).map_or(&[][..], Vec::as_slice);
                camera.to_json(apps)
            })
            .collect()
    }

    pub(super) fn publish(&self) {
        let choice = self.selected_choice();
        let (preset, edited) = self.shown_preset(&choice);
        let presets: Vec<Value> = self
            .presets
            .arranged()
            .iter()
            .map(Preset::to_json)
            .collect();
        let live = self.live_selected();
        self.ctx.state(
            TOPIC,
            json!({
                "service": self.service,
                "off": self.snapshot.off,
                "cameras": self.cameras_json(),
                "selected": self.selected().map(|camera| camera.key.as_str()),
                "on": live.is_some(),
                "source": live
                    .and_then(|camera| camera.engine)
                    .filter(|engine| *engine != Engine::Failed)
                    .map(Engine::as_str),
                "recording": self.clip.is_some(),
                "preset": preset,
                "edited": edited,
                "values": choice.picture.values_json(),
                "fps": choice.picture.fps,
                "mirror": choice.mirror,
                "presets": presets,
                "ranges": knob::ranges_json(),
                "fps_choices": FPS_CHOICES,
                "usage": self.usage.map(Usage::to_json),
            }),
        );
    }
}
