use std::fmt::Display;

use serde_json::{Map, Value, json};
use tokio::task;

use super::choice::Choice;
use super::control::{self, ControlError};
use super::finishing::Capturing;
use super::knob::{FPS_CHOICES, Knob};
use super::picture::{self, Picture};
use super::presets::built_in_named;
use super::requests::Asked;
use super::runner::Runner;
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::modules::theme::settings_file::{
    CAMERA, CAMERA_CAMERAS, CAMERA_ORDER, CAMERA_PRESETS, CameraSetting, Entry,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};

pub(super) const VALUES_ARG: &str = "values";
const FPS_ARG: &str = "fps";
const MIRROR_ARG: &str = "mirror";
const EFFECTS_ARG: &str = "effects";
pub(super) const SET_ARGS_BESIDE_VALUES: [&str; 3] = [FPS_ARG, MIRROR_ARG, EFFECTS_ARG];
const NAME_ARG: &str = "name";
const PRESET_ARG: &str = "preset";
const BEFORE_ARG: &str = "before";
const KEY_ARG: &str = "key";
pub(super) const ON_ARG: &str = "on";
pub(super) const KEEP_ARG: &str = "keep";

#[derive(Clone, Copy)]
enum Verb {
    Set,
    Preset,
    Save,
    Forget,
    Arrange,
    Select,
    Switch,
    Snap,
    Record,
}

impl Verb {
    fn named(verb: &str) -> Option<Verb> {
        Some(match verb {
            "camera.set" => Verb::Set,
            "camera.preset" => Verb::Preset,
            "camera.save" => Verb::Save,
            "camera.forget" => Verb::Forget,
            "camera.arrange" => Verb::Arrange,
            "camera.select" => Verb::Select,
            "camera.switch" => Verb::Switch,
            "camera.snap" => Verb::Snap,
            "camera.record" => Verb::Record,
            _ => return None,
        })
    }

    fn changes_the_picture(self) -> bool {
        matches!(self, Verb::Set | Verb::Preset)
    }
}

pub(super) enum Answer {
    Now(Value),
    Later { asked: AskedLater, request: String },
    Capturing(Capturing),
}

pub(super) enum AskedLater {
    Select(String),
    Switch,
}

pub(super) struct TableWrite {
    table: &'static str,
    entries: Vec<(String, Entry)>,
}

#[must_use]
pub(super) fn camera_write(camera: &str, choice: &Choice) -> TableWrite {
    TableWrite {
        table: CAMERA_CAMERAS,
        entries: vec![(camera.to_string(), choice.entry())],
    }
}

#[must_use]
pub(super) fn camera_table_write(entries: Vec<(String, Entry)>) -> TableWrite {
    TableWrite {
        table: CAMERA,
        entries,
    }
}

fn order_write(order: Vec<String>) -> TableWrite {
    camera_table_write(vec![(CAMERA_ORDER.to_string(), Entry::Texts(order))])
}

fn own_preset_write(name: &str, entry: Entry) -> TableWrite {
    TableWrite {
        table: CAMERA_PRESETS,
        entries: vec![(name.to_string(), entry)],
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded and clamped to the knob's range first"
)]
fn knob_value(knob: Knob, number: f64) -> i64 {
    let range = knob.range();
    number.round().clamp(range.min as f64, range.max as f64) as i64
}

fn changed_values(picture: &mut Picture, values: &Map<String, Value>) -> Result<(), CmdError> {
    for (key, value) in values {
        let knob =
            Knob::named(key).ok_or_else(|| CmdError::bad_request(format!("no value {key}")))?;
        let number = value
            .as_f64()
            .ok_or_else(|| CmdError::bad_request(format!("{key}: a number")))?;
        picture.set(knob, knob_value(knob, number));
    }
    Ok(())
}

fn changed_fps(picture: &mut Picture, fps: &Value) -> Result<(), CmdError> {
    let fps = fps
        .as_i64()
        .filter(|&fps| picture::is_an_fps_choice(fps))
        .ok_or_else(|| CmdError::bad_request(format!("fps: one of {FPS_CHOICES:?}")))?;
    picture.fps = fps;
    Ok(())
}

impl Runner {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        match self.answer(&cmd).await {
            Ok(Answer::Now(value)) => cmd.reply.send(Ok(value)),
            Ok(Answer::Later { asked, request }) => {
                let asked = match asked {
                    AskedLater::Select(camera) => Asked::Select {
                        camera,
                        reply: cmd.reply,
                    },
                    AskedLater::Switch => Asked::Switch { reply: cmd.reply },
                };
                self.requests.ask(asked, request);
            }
            Ok(Answer::Capturing(capturing)) => self.finishing.run(cmd.reply, capturing),
            Err(error) => cmd.reply.send(Err(error)),
        }
    }

    async fn answer(&mut self, cmd: &Cmd) -> Result<Answer, CmdError> {
        let verb = Verb::named(&cmd.verb)
            .ok_or_else(|| CmdError::unknown(format!("no command {}", cmd.verb)))?;
        self.ctx.acting()?;
        let args = &cmd.args;
        let writes = match verb {
            Verb::Snap => return self.snapped().await.map(Answer::Capturing),
            Verb::Record => return self.recorded(args).await,
            Verb::Switch => return switched(args),
            Verb::Select => return self.select(args),
            Verb::Set => self.set(args),
            Verb::Preset => self.preset(args),
            Verb::Save => self.save(args),
            Verb::Forget => self.forget(args),
            Verb::Arrange => self.arrange(args),
        }?;
        self.written(writes).await?;
        self.publish();
        if verb.changes_the_picture() {
            self.selected_pushed();
        }
        Ok(Answer::Now(json!({})))
    }

    fn edited_camera(&self) -> Result<(String, Choice), CmdError> {
        let camera = self
            .selected()
            .ok_or_else(|| CmdError::unavailable("there's no camera".into()))?;
        Ok((camera.key.clone(), self.choice_of(&camera.key)))
    }

    fn set(&self, args: &Value) -> Result<Vec<TableWrite>, CmdError> {
        let values = args.get(VALUES_ARG);
        let fps = args.get(FPS_ARG);
        if values.is_none()
            && SET_ARGS_BESIDE_VALUES
                .iter()
                .all(|arg| args.get(arg).is_none())
        {
            return Err(CmdError::bad_request(format!(
                "{VALUES_ARG}, {FPS_ARG}, {MIRROR_ARG} or {EFFECTS_ARG}"
            )));
        }
        let (camera, mut choice) = self.edited_camera()?;
        if args.get(MIRROR_ARG).is_some() {
            choice.mirror = args::flag(args, MIRROR_ARG)?;
        }
        if args.get(EFFECTS_ARG).is_some() {
            choice.effects = Some(args::flag(args, EFFECTS_ARG)?);
        }
        if let Some(values) = values {
            let values = values
                .as_object()
                .ok_or_else(|| CmdError::bad_request(format!("{VALUES_ARG}: an object")))?;
            changed_values(&mut choice.picture, values)?;
        }
        if let Some(fps) = fps {
            changed_fps(&mut choice.picture, fps)?;
        }
        Ok(vec![camera_write(&camera, &choice)])
    }

    fn preset(&self, args: &Value) -> Result<Vec<TableWrite>, CmdError> {
        let name = args::text(args, NAME_ARG)?;
        let preset = self
            .presets
            .named(name)
            .ok_or_else(|| CmdError::not_found(format!("no preset {name}")))?;
        let (camera, mut choice) = self.edited_camera()?;
        choice.picture = preset.picture;
        choice.preset = Some(preset.name);
        Ok(vec![camera_write(&camera, &choice)])
    }

    fn save(&self, args: &Value) -> Result<Vec<TableWrite>, CmdError> {
        let name = args::text(args, NAME_ARG)?.trim();
        if name.is_empty() {
            return Err(CmdError::bad_request(format!(
                "{NAME_ARG}: a preset's name"
            )));
        }
        if let Some(built_in) = built_in_named(name) {
            return Err(CmdError::new(
                "exists",
                format!("{built_in} is a built-in preset"),
            ));
        }
        let (camera, mut choice) = self.edited_camera()?;
        let numbers = Entry::Integers(choice.picture.values_with_fps());
        choice.preset = Some(name.to_string());
        Ok(vec![
            own_preset_write(name, numbers),
            camera_write(&camera, &choice),
        ])
    }

    fn forget(&self, args: &Value) -> Result<Vec<TableWrite>, CmdError> {
        let name = args::text(args, NAME_ARG)?;
        if let Some(built_in) = built_in_named(name) {
            return Err(CmdError::bad_request(format!(
                "{built_in} is a built-in preset"
            )));
        }
        if !self.presets.is_own(name) {
            return Err(CmdError::not_found(format!(
                "no preset of yours named {name}"
            )));
        }
        let mut writes = vec![own_preset_write(name, Entry::Absent)];
        if let Some(order) = self.presets.order_without(name) {
            writes.push(order_write(order));
        }
        writes.extend(self.choices_without_preset(name));
        Ok(writes)
    }

    fn choices_without_preset(&self, name: &str) -> Option<TableWrite> {
        let entries: Vec<(String, Entry)> = self
            .setting
            .cameras
            .iter()
            .filter(|(_, stored)| stored.preset.as_deref() == Some(name))
            .map(|(camera, stored)| {
                let choice = Choice::from_setting(stored).with_preset_forgotten();
                (camera.clone(), choice.entry())
            })
            .collect();
        (!entries.is_empty()).then_some(TableWrite {
            table: CAMERA_CAMERAS,
            entries,
        })
    }

    fn arrange(&self, args: &Value) -> Result<Vec<TableWrite>, CmdError> {
        let name = args
            .get(PRESET_ARG)
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request(format!("{PRESET_ARG}: a preset's name")))?;
        let before = args.get(BEFORE_ARG).and_then(Value::as_str);
        let order = self.presets.order_placing(name, before).ok_or_else(|| {
            CmdError::not_found(format!("no preset {name}, or none to put it before"))
        })?;
        Ok(vec![order_write(order)])
    }

    fn select(&self, args: &Value) -> Result<Answer, CmdError> {
        let camera = args::text(args, KEY_ARG)?;
        if self.snapshot.camera(camera).is_none() {
            return Err(CmdError::not_found(format!("no camera {camera}")));
        }
        Ok(Answer::Later {
            asked: AskedLater::Select(camera.to_string()),
            request: control::select_request(camera),
        })
    }

    fn selected_pushed(&mut self) {
        if let Some(camera) = self.selected().map(|camera| camera.key.clone()) {
            self.choice_pushed(&camera);
        }
    }

    pub(super) async fn written(&mut self, writes: Vec<TableWrite>) -> Result<(), CmdError> {
        let files = self.files.clone();
        let setting = task::spawn_blocking(move || files_written(&files, &writes))
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))??;
        self.take_setting(setting);
        Ok(())
    }
}

fn switched(args: &Value) -> Result<Answer, CmdError> {
    let on = args::flag(args, ON_ARG)?;
    Ok(Answer::Later {
        asked: AskedLater::Switch,
        request: control::switch_request(on),
    })
}

#[must_use]
pub(super) fn failed(error: &dyn Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

#[must_use]
pub(super) fn refusal(error: &ControlError) -> CmdError {
    match error {
        ControlError::Unreachable(_) => CmdError::unavailable(error.to_string()),
        _ => failed(error),
    }
}

fn files_written(files: &SettingsFiles, writes: &[TableWrite]) -> Result<CameraSetting, CmdError> {
    let mut settings = None;
    for write in writes {
        let entries: Vec<(&str, Entry)> = write
            .entries
            .iter()
            .map(|(key, entry)| (key.as_str(), entry.clone()))
            .collect();
        let written = files.written(Mode::Save, write.table, &entries);
        settings = Some(written.map_err(|error| failed(&error))?);
    }
    Ok(settings.expect("every command writes a table").camera)
}
