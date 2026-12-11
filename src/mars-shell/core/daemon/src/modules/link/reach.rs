use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::bar::{self, BAR_TOPIC, Linked};
use super::device_kind::{self, DeviceKind};
use super::devices::Device;
use super::info::{self, Info};
use super::linking::{NOT_RUNNING, refused};
use super::panel::{self, CameraRow, DEVICES_TOPIC, LENSES_TOPIC, Seen};
use super::send::{self, Delivery, Offered};
use super::service::Service;
use super::switches::{self, Switch};
use super::transfers::{self, Arrival, Transfers};
use crate::args;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::spawn;
use crate::util::bus_call::CallError;
use crate::util::charge::Levels;
use crate::util::file_chooser::{self, Ask, AskingApp};
use crate::util::{now_s, random_hex, send_if_listening, xdg};
use mars_fetch::download;

const ARRANGEMENT_TOPIC: &str = "arrangement";
const DRAG_TOPIC: &str = "drag";
const PANEL_SURFACE: &str = "devices";
const SHELF_SURFACE: &str = "devices.shelf";
const PICTURES_FOLDER: &str = "mars/link-send";
const MAX_PICTURE_BYTES: u64 = 50 * 1024 * 1024;
const PICTURE_NAME: &str = "picture";
const UNKNOWN_DEVICE: &str = "No paired device has that key";
const NOT_CONNECTED: &str = "isn't connected";
const NO_TRANSFER: &str = "No running transfer has that id";
const NO_SAVED_FILE: &str = "No received file has that id";
const PICTURE_FAILED: &str = "Couldn't download the picture";
const CHOOSER_APP: &str = "Devices";
const CHOOSER_APP_ICON: &str = "phone";
const CHOOSER_KEY: &str = "link";

pub(super) enum Came {
    Transfers(Result<Vec<transfers::Row>, CallError>),
    Info(Result<Vec<info::Row>, CallError>),
    Cameras {
        owner: u64,
        rows: Result<Vec<CameraRow>, CallError>,
    },
    Microphone(Result<String, CallError>),
    Named {
        id: u64,
        name: String,
    },
}

pub(super) struct Reach {
    ctx: Ctx,
    service: Service,
    came: UnboundedSender<Came>,
    devices: Vec<Device>,
    speakers_on: Vec<String>,
    transfers: Transfers,
    info: HashMap<String, Info>,
    cameras_withheld: Option<Vec<String>>,
    owner: u64,
    microphone: String,
    used: HashMap<String, u64>,
    warn_at: i64,
    shown: bool,
    present: bool,
}

impl Reach {
    pub(super) fn new(ctx: Ctx, service: Service, came: UnboundedSender<Came>) -> Reach {
        Reach {
            ctx,
            service,
            came,
            devices: Vec::new(),
            speakers_on: Vec::new(),
            transfers: Transfers::default(),
            info: HashMap::new(),
            cameras_withheld: None,
            owner: 0,
            microphone: String::new(),
            used: HashMap::new(),
            warn_at: Levels::default().warn_at,
            shown: false,
            present: false,
        }
    }

    #[must_use]
    pub(super) fn takes(verb: &str, args: &Value) -> bool {
        matches!(verb, "link.send" | "link.clear_transfers" | "link.reveal")
            || switches::switch_for(verb, args).is_some()
    }

    #[must_use]
    pub(super) fn wants_arrangement(&self) -> bool {
        self.shown || self.devices.iter().any(Device::is_linked)
    }

    #[must_use]
    pub(super) fn surfaces_show_it(surfaces: &BTreeSet<String>) -> bool {
        surfaces.contains(PANEL_SURFACE) || surfaces.contains(SHELF_SURFACE)
    }

    pub(super) fn owner_changed(&mut self, present: bool) {
        self.present = present;
        self.owner += 1;
        self.info.clear();
        self.cameras_withheld = None;
        self.microphone.clear();
        self.ctx.state(LENSES_TOPIC, json!({}));
        if present {
            self.ask_transfers();
            self.cameras_changed();
            if self.shown {
                self.ask_panel();
            }
        }
    }

    pub(super) fn devices_changed(&mut self, devices: &[Device]) {
        self.devices = devices.to_vec();
        self.publish();
    }

    pub(super) fn sound_changed(&mut self, speakers_on: Vec<String>) {
        self.speakers_on = speakers_on;
        if self.shown {
            self.ask(|service| async move { Came::Microphone(service.microphone_source().await) });
            self.publish_panel();
        }
    }

    pub(super) fn transfer_changed(&mut self, row: transfers::Row) {
        let key = row.1.clone();
        if self.transfers.merge(row) == Arrival::New {
            self.used_now(key);
        }
        self.publish();
    }

    pub(super) fn info_changed(&self) {
        if self.shown {
            self.ask(|service| async move { Came::Info(service.device_info().await) });
        }
    }

    pub(super) fn cameras_changed(&self) {
        let owner = self.owner;
        self.ask(move |service| async move {
            let rows = service.cameras().await;
            Came::Cameras { owner, rows }
        });
    }

    pub(super) fn arrangement_changed(&self) {
        self.publish();
    }

    pub(super) fn warn_level_changed(&mut self, warn_at: i64) {
        if warn_at == self.warn_at {
            return;
        }
        self.warn_at = warn_at;
        if self.info.values().any(Info::has_battery) {
            self.publish_panel();
        }
    }

    pub(super) fn shown_changed(&mut self, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if shown {
            self.publish_panel();
            self.ask_panel();
        }
    }

    fn used_now(&mut self, key: String) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "unix seconds now, floored, fit a u64 for ages"
        )]
        let now = now_s().floor() as u64;
        self.used.insert(key, now);
    }

    fn ask<F, Fut>(&self, asking: F)
    where
        F: FnOnce(Service) -> Fut,
        Fut: Future<Output = Came> + Send + 'static,
    {
        let (came, answer) = (self.came.clone(), asking(self.service.clone()));
        self.ctx.spawn(async move {
            send_if_listening(&came, answer.await);
        });
    }

    fn ask_transfers(&self) {
        self.ask(|service| async move { Came::Transfers(service.transfers().await) });
    }

    fn ask_panel(&self) {
        let service = self.service.clone();
        self.ctx.spawn(async move {
            if let Err(error) = service.ask_device_info().await {
                log::info!("link: asking the devices for fresh info: {error}");
            }
        });
        self.info_changed();
        self.ask(|service| async move { Came::Microphone(service.microphone_source().await) });
    }

    pub(super) fn came(&mut self, came: Came) {
        match came {
            Came::Transfers(Ok(rows)) => {
                for key in self.transfers.running_now(rows) {
                    self.used_now(key);
                }
                self.publish();
            }
            Came::Info(Ok(rows)) => {
                self.info = info::by_key(rows);
                self.publish_panel();
            }
            Came::Cameras { owner, rows } => self.cameras_came(owner, rows),
            Came::Microphone(Ok(key)) => {
                self.microphone = key;
                self.publish_panel();
            }
            Came::Named { id, name } => {
                self.transfers.name(id, name);
                self.publish_panel();
            }
            Came::Transfers(Err(error)) | Came::Info(Err(error)) | Came::Microphone(Err(error)) => {
                log::info!("link: reading what the devices panel shows: {error}");
            }
        }
    }

    fn cameras_came(&mut self, owner: u64, rows: Result<Vec<CameraRow>, CallError>) {
        if owner != self.owner {
            return;
        }
        match rows {
            Ok(rows) => {
                self.ctx.state(LENSES_TOPIC, panel::lenses_json(&rows));
                self.cameras_withheld = Some(panel::withheld_cameras(rows));
                self.publish_panel();
            }
            Err(error) => log::info!("link: reading what the devices panel shows: {error}"),
        }
    }

    fn publish(&self) {
        self.publish_bar();
        self.publish_panel();
    }

    fn arrangement(&self) -> Value {
        self.ctx.hub.get(ARRANGEMENT_TOPIC).unwrap_or_default()
    }

    fn publish_bar(&self) {
        let arrangement = self.arrangement();
        let linked: Vec<Linked<'_>> = self
            .devices
            .iter()
            .filter(|device| device.is_linked())
            .map(|device| Linked {
                name: &device.name,
                kind: DeviceKind::of(device_kind::drawn(&arrangement, &device.key)),
            })
            .collect();
        let shown = bar::bar(
            &linked,
            self.transfers.progress(),
            self.transfers.finished(),
        );
        self.ctx.state(BAR_TOPIC, shown);
    }

    fn publish_panel(&self) {
        if !self.shown {
            return;
        }
        let arrangement = self.arrangement();
        let devices = panel::devices_json(&Seen {
            devices: &self.devices,
            info: &self.info,
            arrangement: &arrangement,
            speakers_on: &self.speakers_on,
            cameras_withheld: self.cameras_withheld.as_deref(),
            microphone: &self.microphone,
            used: &self.used,
            warn_at: self.warn_at,
        });
        let device_name = |key: &str| {
            self.devices
                .iter()
                .find(|device| device.key == key)
                .map(|device| device.name.clone())
                .unwrap_or_default()
        };
        self.ctx.state(
            DEVICES_TOPIC,
            json!({
                "devices": devices,
                "transfers": self.transfers.json(&device_name),
            }),
        );
    }

    pub(super) fn command(&mut self, cmd: Cmd) {
        if cmd.verb == "link.clear_transfers" {
            self.transfers.clear_finished();
            self.publish_panel();
            return cmd.reply.send(Ok(json!({})));
        }
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        if !self.present {
            return cmd.reply.err(CmdError::unavailable(NOT_RUNNING.into()));
        }
        let answer = match cmd.verb.as_str() {
            "link.send" => self.send(&cmd.args),
            "link.reveal" => self.reveal(&cmd.args),
            verb => match switches::switch_for(verb, &cmd.args) {
                Some(Ok(switch)) => self.switch(switch),
                Some(Err(error)) => Err(error),
                None => Err(CmdError::unknown(format!("no command {verb}"))),
            },
        };
        match answer {
            Ok(task) => {
                let reply = cmd.reply;
                self.ctx.spawn(async move { reply.send(task.await) });
            }
            Err(error) => cmd.reply.err(error),
        }
    }

    fn device(&self, key: &str) -> Result<Device, CmdError> {
        self.devices
            .iter()
            .find(|device| device.key == key)
            .cloned()
            .ok_or_else(|| CmdError::not_found(UNKNOWN_DEVICE.into()))
    }

    fn send(&mut self, args: &Value) -> Result<Answer, CmdError> {
        let device = self.device(send::key(args)?)?;
        if send::chooses_files(args) {
            return Ok(self.send_chosen(device));
        }
        let image = self
            .ctx
            .hub
            .get(DRAG_TOPIC)
            .is_some_and(|drag| drag["image"] == true);
        let offered = if image {
            Offered::Picture
        } else {
            Offered::NoPicture
        };
        let deliveries = send::deliveries(args, offered)?;
        self.used_now(device.key.clone());
        self.publish_panel();
        let (service, came) = (self.service.clone(), self.came.clone());
        Ok(Box::pin(async move {
            for delivery in deliveries {
                deliver(&service, &came, &device, delivery).await?;
            }
            Ok(json!({}))
        }))
    }

    fn send_chosen(&mut self, device: Device) -> Answer {
        self.used_now(device.key.clone());
        self.publish_panel();
        let (service, came) = (self.service.clone(), self.came.clone());
        let hub = self.ctx.hub.clone();
        Box::pin(async move {
            let chosen = chosen_files(&hub, &device.name).await?;
            if !chosen.is_empty() {
                send_files(&service, &came, &device.key, &chosen).await?;
            }
            Ok(json!({}))
        })
    }

    fn reveal(&self, args: &Value) -> Result<Answer, CmdError> {
        let id = args.get("id").and_then(Value::as_u64);
        let saved = id
            .and_then(|id| self.transfers.saved_file(id))
            .map(Path::to_path_buf)
            .ok_or_else(|| CmdError::not_found(NO_SAVED_FILE.into()))?;
        let token = args::activation_token(args)?;
        let hub = self.ctx.hub.clone();
        Ok(Box::pin(async move {
            let folder = folder_of(saved).await;
            spawn::open_as_app(&hub, &folder.to_string_lossy(), token).await?;
            Ok(json!({}))
        }))
    }

    fn switch(&mut self, switch: Switch) -> Result<Answer, CmdError> {
        let service = self.service.clone();
        let named = |key: &str| self.device(key).map(|device| device.name);
        let task: Answer = match switch {
            Switch::Display { key, on } => {
                named(&key)?;
                Box::pin(async move { done(service.set_display(&key, on).await) })
            }
            Switch::Speaker { key, on } => {
                let name = named(&key)?;
                Box::pin(async move { reached(service.set_speaker(&key, on).await, &name) })
            }
            Switch::CameraOffered { key, on } => {
                named(&key)?;
                Box::pin(async move { done(service.set_camera_offered(&key, on).await) })
            }
            Switch::CameraLens { key, lens } => {
                named(&key)?;
                Box::pin(async move { done(service.set_camera_lens(&key, &lens).await) })
            }
            Switch::MicrophoneSource(key) => {
                if !key.is_empty() {
                    named(&key)?;
                }
                Box::pin(async move { done(service.set_microphone_source(&key).await) })
            }
            Switch::CancelTransfer(id) => {
                if !self.transfers.is_running(id) {
                    return Err(CmdError::not_found(NO_TRANSFER.into()));
                }
                Box::pin(async move {
                    match service.cancel_transfer(id).await {
                        Ok(true) => Ok(json!({})),
                        Ok(false) => Err(CmdError::not_found(NO_TRANSFER.into())),
                        Err(error) => Err(refused(&error)),
                    }
                })
            }
        };
        Ok(task)
    }
}

type Answer = std::pin::Pin<Box<dyn Future<Output = Result<Value, CmdError>> + Send>>;

fn done(answer: Result<(), CallError>) -> Result<Value, CmdError> {
    answer.map(|()| json!({})).map_err(|error| refused(&error))
}

fn reached(answer: Result<bool, CallError>, name: &str) -> Result<Value, CmdError> {
    match answer {
        Ok(true) => Ok(json!({})),
        Ok(false) => Err(CmdError::new("failed", format!("{name} {NOT_CONNECTED}"))),
        Err(error) => Err(refused(&error)),
    }
}

async fn deliver(
    service: &Service,
    came: &UnboundedSender<Came>,
    device: &Device,
    delivery: Delivery,
) -> Result<(), CmdError> {
    let key = device.key.as_str();
    match delivery {
        Delivery::Files(paths) => send_files(service, came, key, &paths).await,
        Delivery::Picture(url) => {
            let path = downloaded_picture(&url).await?;
            send_files(service, came, key, &[path]).await
        }
        Delivery::Link(url) => reached(service.open_url(key, &url).await, &device.name).map(drop),
        Delivery::Text(text) => {
            reached(service.send_text(key, &text).await, &device.name).map(drop)
        }
    }
}

async fn send_files(
    service: &Service,
    came: &UnboundedSender<Came>,
    key: &str,
    paths: &[String],
) -> Result<(), CmdError> {
    let id = service
        .send_files(key, paths)
        .await
        .map_err(|error| refused(&error))?;
    let name = send::files_name(paths);
    send_if_listening(came, Came::Named { id, name });
    Ok(())
}

async fn chosen_files(hub: &Hub, device_name: &str) -> Result<Vec<String>, CmdError> {
    let title = format!("Send to {device_name}");
    let ask = Ask {
        app: AskingApp::of_the_shell(CHOOSER_APP, CHOOSER_APP_ICON),
        key: CHOOSER_KEY,
        title: &title,
        filter: None,
        multiple: true,
        folder: None,
    };
    let chosen = file_chooser::files_chosen(hub, &ask).await?;
    Ok(chosen
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect())
}

async fn downloaded_picture(url: &str) -> Result<String, CmdError> {
    let folder = xdg::cache().join(PICTURES_FOLDER).join(random_hex());
    let path = folder.join(picture_name(url));
    let fetched = async {
        tokio::fs::create_dir_all(&folder)
            .await
            .map_err(|error| error.to_string())?;
        download::downloaded(url, &path, MAX_PICTURE_BYTES)
            .await
            .map_err(|error| error.to_string())
    };
    match fetched.await {
        Ok(()) => Ok(path.to_string_lossy().into_owned()),
        Err(why) => Err(CmdError::new("failed", format!("{PICTURE_FAILED}: {why}"))),
    }
}

fn picture_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let safe: String = last
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if safe.trim_matches('.').is_empty() {
        PICTURE_NAME.to_string()
    } else {
        safe
    }
}

async fn folder_of(saved: PathBuf) -> PathBuf {
    let is_folder = tokio::fs::metadata(&saved)
        .await
        .is_ok_and(|meta| meta.is_dir());
    if is_folder {
        return saved;
    }
    saved.parent().map_or(saved.clone(), Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_downloaded_picture_keeps_a_safe_name_from_its_url() {
        assert_eq!(
            picture_name("https://x.org/a/cat%201.png?w=200"),
            "cat201.png"
        );
        assert_eq!(picture_name("https://x.org/"), PICTURE_NAME);
        assert_eq!(picture_name("https://x.org/../"), PICTURE_NAME);
    }
}
