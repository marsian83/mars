use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::anchoring::{self, Placed};
use super::arranging::{Arranging, Lighting, MIRROR_ANSWER, NotApplied};
use super::chains;
use super::change::{Change, ChangeError, What};
use super::device_places::{DeviceKey, DevicePlace};
use super::geometry::Point;
use super::identity::ScreenId;
use super::layout::LayoutError;
use super::pointers;
use super::screen::Use;
use super::trial::{Tick, Trial};
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::send_if_listening;

const PROFILE_KEY: &str = "arrangement";
const PROFILE_TITLE: &str = "Colour profile";
const PROFILE_FILTER: &str = "ICC profiles";
const PROFILE_GLOBS: [&str; 2] = ["*.icc", "*.icm"];
const NAME_IS_NOT_TEXT: &str =
    "That file or its folder has a name Mars can't read. Rename it, then choose it again";
const NO_SUCH_DEVICE: &str = "That device isn't connected";
const CANNOT_ROUTE_AUDIO: &str = "Bluetooth audio can't be changed for it right now";
const CANNOT_PAIR: &str = "Bluetooth can't pair with it right now";
const NOTHING_LIT: &str = "No screen is lit to sit beside";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    OnThePage,
    InANote,
}

pub(super) struct Chosen {
    cmd: Cmd,
    id: ScreenId,
    path: Result<Option<PathBuf>, CmdError>,
}

fn layout_error(error: LayoutError) -> CmdError {
    match error {
        LayoutError::UnknownThing => {
            CmdError::new("unknown_thing", "That screen isn't connected".into())
        }
        LayoutError::LastScreen => {
            CmdError::new("last_screen", "Another screen has to stay on".into())
        }
        LayoutError::NotInThePicture => {
            CmdError::bad_request("only a main or extended screen has a place".into())
        }
    }
}

fn no_such_device() -> CmdError {
    CmdError::new("unknown_thing", NO_SUCH_DEVICE.into())
}

fn change_error(error: ChangeError) -> CmdError {
    match error {
        ChangeError::BadRequest(text) => CmdError::bad_request(text),
        ChangeError::Layout(error) => layout_error(error),
    }
}

impl Arranging {
    pub(super) async fn command(&mut self, cmd: Cmd, chooser: &UnboundedSender<Chosen>) {
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        let answer = match cmd.verb.as_str() {
            "arrangement.place"
            | "arrangement.main"
            | "arrangement.use"
            | "arrangement.set"
            | "arrangement.profile" => match Change::asked(&cmd.verb, &cmd.args) {
                Ok(Change {
                    id,
                    what: What::Place(at),
                }) if self.pointer(&DeviceKey(id.0.clone())).is_some() => {
                    self.device_placed(DeviceKey(id.0), at).await
                }
                Ok(change) => self.changed(&change, Asked::OnThePage).await,
                Err(error) => Err(change_error(error)),
            },
            "arrangement.keep" => self.kept().await,
            "arrangement.revert" => self.reverted().await,
            "arrangement.choose" => self.choices_changed(&cmd.args).await,
            "arrangement.device" => self.device_switched(&cmd.args).await,
            "arrangement.display" => return self.display_switched(cmd),
            "arrangement.pair_bluetooth" => self.bluetooth_paired(&cmd.args).await,
            "arrangement.answered" => self.answered(&cmd.args).await,
            "arrangement.profile.choose" => return self.choose_profile(cmd, chooser),
            "arrangement.front" => {
                self.front(&cmd.args).await;
                Ok(())
            }
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        cmd.reply.send(answer.map(|()| json!({})));
    }

    async fn front(&mut self, args: &Value) {
        let words: Vec<&str> = args["words"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        match words.as_slice() {
            ["lid"] => self.lid_moved().await,
            _ => log::info!("arrangement: unknown front door words {words:?}"),
        }
    }

    async fn changed(&mut self, change: &Change, asked: Asked) -> Result<(), CmdError> {
        let tried = change.risky() && asked == Asked::OnThePage;
        if tried && self.trial.is_some() {
            return Err(CmdError::new(
                "trying",
                "Keep or undo the last change first".into(),
            ));
        }
        let before = self.in_effect().clone();
        let after = change
            .applied(&before, &self.connected)
            .map_err(change_error)?;
        if let Err(not_applied) = self.applied(&before, &after, Lighting::Seen).await {
            if matches!(not_applied, NotApplied::Failed(_)) {
                let wanted = if tried { &after } else { &before };
                self.shown_after_a_failure(wanted, tried).await;
                self.publish();
            }
            return Err(not_applied.into());
        }
        if tried {
            self.trial = Some(Trial::started(after));
        } else if let Some(trial) = self.trial.as_mut() {
            trial.tried = after;
        } else {
            self.saved = after;
            let written = self.written().await;
            self.publish();
            return written;
        }
        self.publish();
        Ok(())
    }

    async fn device_placed(&mut self, key: DeviceKey, dropped_at: Point) -> Result<(), CmdError> {
        let placed = self.placed_devices();
        let carried = placed
            .iter()
            .find(|device| device.key == key)
            .ok_or_else(no_such_device)?;
        let others: Vec<&Placed> = placed.iter().filter(|device| device.key != key).collect();
        let name = self
            .pointer(&key)
            .map(|pointer| pointer.name.clone())
            .ok_or_else(no_such_device)?;
        let (landed, anchor) =
            anchoring::dropped(self.in_effect(), carried.rect.size, dropped_at, &others)
                .ok_or_else(|| CmdError::unavailable(NOTHING_LIT.into()))?;
        let moved = Placed {
            rect: landed,
            beside: anchor.beside.clone(),
            ..carried.clone()
        };
        let left_behind = chains::left_behind(self.in_effect(), &moved, &placed);
        let Some(remembered) = self.remembered.as_mut() else {
            return Err(CmdError::unavailable(NOTHING_LIT.into()));
        };
        for (child, kept) in left_behind {
            if let Some(place) = remembered.devices.get_mut(&child) {
                place.anchor = kept;
            }
        }
        let pointer = remembered
            .devices
            .get(&key)
            .is_none_or(|place| place.pointer);
        remembered.devices.put_first(
            key,
            DevicePlace {
                name,
                anchor,
                pointer,
            },
        );
        let written = self.written().await;
        self.publish();
        written
    }

    async fn device_switched(&mut self, args: &Value) -> Result<(), CmdError> {
        let key = args
            .get("id")
            .and_then(Value::as_str)
            .map(|id| DeviceKey(id.into()))
            .ok_or_else(|| CmdError::bad_request("id: a device's id".into()))?;
        let pointer = args.get("pointer").and_then(Value::as_bool);
        let bluetooth_audio = args.get("bluetooth_audio").and_then(Value::as_bool);
        let shown = self.placed_devices().iter().any(|device| device.key == key);
        match (pointer, bluetooth_audio) {
            (Some(on), _) => {
                let place = self
                    .remembered
                    .as_mut()
                    .and_then(|remembered| remembered.devices.get_mut(&key))
                    .filter(|_| shown)
                    .ok_or_else(no_such_device)?;
                place.pointer = on;
                let written = self.written().await;
                self.publish();
                written?;
                pointers::set_pointer_sharing(&key.0, on)
                    .await
                    .map_err(|error| CmdError::new("failed", error.to_string()))
            }
            (None, Some(on)) => {
                if !shown {
                    return Err(no_such_device());
                }
                let allowed = pointers::set_bluetooth_audio(&key.0, on)
                    .await
                    .map_err(|error| CmdError::new("failed", error.to_string()))?;
                if allowed {
                    Ok(())
                } else {
                    Err(CmdError::unavailable(CANNOT_ROUTE_AUDIO.into()))
                }
            }
            (None, None) => Err(CmdError::bad_request(
                "pointer or bluetooth_audio: true or false".into(),
            )),
        }
    }

    async fn bluetooth_paired(&mut self, args: &Value) -> Result<(), CmdError> {
        let key = args
            .get("id")
            .and_then(Value::as_str)
            .map(|id| DeviceKey(id.into()))
            .ok_or_else(|| CmdError::bad_request("id: a device's id".into()))?;
        let bluetooth = self
            .pointer(&key)
            .map(|pointer| pointer.bluetooth)
            .ok_or_else(no_such_device)?;
        let asked = pointers::pair_bluetooth(&key.0)
            .await
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
        if !asked {
            return Err(CmdError::unavailable(CANNOT_PAIR.into()));
        }
        self.pair_asked.retain(|(asked, _)| *asked != key);
        self.pair_asked.push((key, bluetooth));
        self.publish();
        Ok(())
    }

    fn display_switched(&self, cmd: Cmd) {
        let key = cmd.args.get("id").and_then(Value::as_str);
        let on = cmd.args.get("on").and_then(Value::as_bool);
        let (Some(key), Some(on)) = (key, on) else {
            return cmd.reply.err(CmdError::bad_request(
                "id: a device's id, on: true or false".into(),
            ));
        };
        let key = key.to_string();
        if !self
            .placed_devices()
            .iter()
            .any(|device| device.key.0 == key)
        {
            return cmd.reply.err(no_such_device());
        }
        self.ctx.spawn(async move {
            let answer = pointers::set_display(&key, on)
                .await
                .map(|()| json!({}))
                .map_err(|error| CmdError::new("failed", error.to_string()));
            cmd.reply.send(answer);
        });
    }

    async fn kept(&mut self) -> Result<(), CmdError> {
        let Some(trial) = &self.trial else {
            return Ok(());
        };
        self.saved = trial.tried.clone();
        self.trial = None;
        let written = self.written().await;
        self.publish();
        written
    }

    pub(super) async fn reverted(&mut self) -> Result<(), CmdError> {
        let Some(trial) = &self.trial else {
            return Ok(());
        };
        let tried = trial.tried.clone();
        let saved = self.saved.clone();
        let applied = self.applied(&tried, &saved, Lighting::Seen).await;
        match &applied {
            Ok(()) => self.trial = None,
            Err(NotApplied::WouldGoDark) => self.going_back_waits(),
            Err(NotApplied::Failed(_)) => {
                self.shown_after_a_failure(&saved, true).await;
                self.going_back_waits();
            }
        }
        self.publish();
        applied.map_err(CmdError::from)
    }

    pub(super) async fn drop_left_over_trial(&mut self) {
        if let Err(error) = self.reverted().await {
            log::warn!(
                "arrangement: going back as a Settings window came or went: {}",
                error.msg
            );
        }
    }

    fn going_back_waits(&mut self) {
        if let Some(trial) = self.trial.as_mut() {
            trial.seconds_left = 0;
        }
    }

    pub(super) async fn tick(&mut self) {
        let Some(trial) = self.trial.as_mut() else {
            return;
        };
        match trial.ticked() {
            Tick::StillWaiting => self.publish(),
            Tick::TimeIsUp => {
                if let Err(error) = self.reverted().await {
                    log::warn!("arrangement: going back after the trial: {}", error.msg);
                }
            }
            Tick::StillGoingBack => {
                if let Err(error) = self.reverted().await {
                    log::debug!("arrangement: still going back: {}", error.msg);
                }
            }
        }
    }

    async fn choices_changed(&mut self, args: &Value) -> Result<(), CmdError> {
        let Some(remembered) = self.remembered.as_mut() else {
            return Err(CmdError::unavailable("no screens read yet".into()));
        };
        remembered.choices = remembered
            .choices
            .chosen(args)
            .map_err(CmdError::bad_request)?;
        let written = self.written().await;
        self.publish();
        written
    }

    async fn answered(&mut self, args: &Value) -> Result<(), CmdError> {
        let Some(id) = args
            .get("key")
            .and_then(Value::as_str)
            .and_then(|key| key.strip_prefix(MIRROR_ANSWER))
            .map(|id| ScreenId(id.into()))
        else {
            return Ok(());
        };
        if self.connected.output(&id).is_none() {
            return Ok(());
        }
        let change = Change {
            id,
            what: What::Use(Use::Mirror),
        };
        self.changed(&change, Asked::InANote).await
    }

    fn choose_profile(&self, cmd: Cmd, chooser: &UnboundedSender<Chosen>) {
        let Some(id) = cmd.args.get("id").and_then(Value::as_str).map(String::from) else {
            return cmd
                .reply
                .err(CmdError::bad_request("id: a thing's id".into()));
        };
        let id = ScreenId(id);
        if self.connected.output(&id).is_none() {
            return cmd.reply.err(layout_error(LayoutError::UnknownThing));
        }
        let chooser = chooser.clone();
        let hub = self.ctx.hub.clone();
        self.ctx.spawn(async move {
            let path = profile_chosen(&hub).await;
            send_if_listening(&chooser, Chosen { cmd, id, path });
        });
    }

    pub(super) async fn profile_chosen(&mut self, chosen: Chosen) {
        let Chosen { cmd, id, path } = chosen;
        let path = match path {
            Ok(Some(path)) => path,
            Ok(None) => return cmd.reply.ok(json!({"path": null})),
            Err(error) => return cmd.reply.err(error),
        };
        let Some(path) = path.to_str() else {
            return cmd
                .reply
                .err(CmdError::bad_request(NAME_IS_NOT_TEXT.into()));
        };
        let args = json!({"id": id.0, "path": path});
        let answer = match Change::asked("arrangement.profile", &args) {
            Ok(change) => self.changed(&change, Asked::OnThePage).await,
            Err(error) => Err(change_error(error)),
        };
        cmd.reply.send(answer.map(|()| json!({"path": path})));
    }
}

async fn profile_chosen(hub: &Hub) -> Result<Option<PathBuf>, CmdError> {
    let ask = Ask {
        app: AskingApp::settings(),
        key: PROFILE_KEY,
        title: PROFILE_TITLE,
        filter: Some(Filter::of_globs(PROFILE_FILTER, &PROFILE_GLOBS)),
        multiple: false,
        folder: None,
    };
    let chosen = file_chooser::files_chosen(hub, &ask).await?;
    Ok(chosen.into_iter().next())
}
