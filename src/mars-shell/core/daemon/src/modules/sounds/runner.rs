use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::future;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::catalog::{Catalog, Source};
use super::choice::{Choice, Chosen, Effective};
use super::commands::Change;
use super::events::{EventId, Group, KEY_PRESS, LOGIN, POINTER_CLICK};
use super::folder::{self, Job, Placement, Slot};
use super::player::{Heard, Player};
use super::preview::Previews;
use super::usb::{self, UsbSounds};
use super::volumes::Volumes;
use crate::mailbox::{CmdError, Reply};
use crate::module::Ctx;
use crate::modules::clicks::Cuts;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{self, Entry};
use crate::util;
use crate::util::inotify::{Inotify, dir_changes};
use crate::util::uevent::{self, Uevent, Uevents};

const CATALOG_FOLDER: &str = "sounds";
const CATALOG_SETTLE: Duration = Duration::from_millis(40);
const LOGIN_MARK: &str = "login-sound";
const SESSION_TOPIC: &str = "session";

pub(super) struct Applied {
    choice: Choice,
    placement: Result<Placement, CmdError>,
    reply: Option<Reply>,
}

#[derive(Clone, Debug, PartialEq)]
struct ClicksTold {
    said: Value,
    chosen: [Option<Chosen>; 2],
}

pub(super) struct SettingsWrite {
    pub table: &'static str,
    pub entries: Vec<(String, Entry)>,
}

pub(super) struct Runner {
    pub ctx: Ctx,
    folder: PathBuf,
    catalog_dir: Option<PathBuf>,
    pub catalog: Catalog,
    pub choice: Choice,
    pub effective: Effective,
    pub volumes: Volumes,
    placement: Placement,
    busy: BTreeSet<EventId>,
    bytes: u64,
    pub waiting: VecDeque<Change>,
    applying: JoinSet<Applied>,
    pub player: Player,
    pub previews: Previews,
    clicks_told: Option<ClicksTold>,
    usb: UsbSounds,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Runner> {
        let catalog_dir = schemes::source_dir().map(|theme| theme.join(CATALOG_FOLDER));
        let folder = folder::sounds_folder();
        let read_dir = catalog_dir.clone();
        let read_folder = folder.clone();
        let (catalog, setting, placement, bytes) = tokio::task::spawn_blocking(move || {
            let catalog = read_dir.as_deref().map(Catalog::read).unwrap_or_default();
            let setting =
                settings_file::settings_or_default(&settings_file::settings_path()).sounds;
            let placement = Placement::read(&read_folder);
            (
                catalog,
                setting,
                placement,
                folder::bytes_on_disk(&read_folder),
            )
        })
        .await?;
        let choice = Choice::from_setting(&setting);
        let mut runner = Runner {
            ctx,
            folder,
            catalog_dir,
            effective: choice.effective(&catalog),
            catalog,
            choice,
            volumes: Volumes::from_setting(&setting),
            placement,
            busy: BTreeSet::new(),
            bytes,
            waiting: VecDeque::new(),
            applying: JoinSet::new(),
            player: Player::default(),
            previews: Previews::default(),
            clicks_told: None,
            usb: UsbSounds::started(Instant::now(), util::time_asleep()),
        };
        runner.publish_catalog();
        runner.publish();
        runner.tell_clicks();
        runner.greet_the_login().await;
        if runner.ctx.acting().is_ok() {
            runner.waiting.push_back(Change::Reconcile);
            runner.start_next();
        }
        Ok(runner)
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let inotify = Inotify::new()?;
        let catalog_watch = self.catalog_dir.as_deref().and_then(|dir| {
            inotify
                .add(dir, dir_changes())
                .inspect_err(|error| log::warn!("{}: {error}", dir.display()))
                .ok()
        });
        let uevents = usb::opened();
        let mut session = self.ctx.hub.follow(&[SESSION_TOPIC]);
        loop {
            tokio::select! {
                cmd = self.ctx.cmd() => self.command(cmd).await,
                Some(applied) = self.applying.join_next(), if !self.applying.is_empty() => {
                    match applied {
                        Ok(applied) => self.finished(applied).await,
                        Err(error) => {
                            log::warn!("applying the sounds: {error}");
                            self.busy.clear();
                            self.publish();
                            self.start_next();
                        }
                    }
                }
                Some(fetched) = self.previews.running.join_next(), if !self.previews.running.is_empty() => {
                    match fetched {
                        Ok(fetched) => self.previewed(fetched),
                        Err(error) => log::warn!("a sound preview: {error}"),
                    }
                }
                Some(_) = self.player.playing.join_next(), if !self.player.playing.is_empty() => {}
                events = inotify.events() => {
                    let events = events?;
                    if catalog_watch.is_some_and(|watch| events.iter().any(|event| event.wd == watch)) {
                        tokio::time::sleep(CATALOG_SETTLE).await;
                        self.catalog_changed().await;
                    }
                }
                read = usb_messages(uevents.as_ref()) => self.usb_heard(&read?),
                _ = session.changed_topics() => {
                    self.usb.notice_sleep(Instant::now(), util::time_asleep());
                }
            }
        }
    }

    async fn greet_the_login(&mut self) {
        if util::first_this_login(&self.ctx.opts.dir, LOGIN_MARK).await {
            self.play(EventId::named(LOGIN));
        }
    }

    pub(super) fn play(&mut self, event: EventId) {
        let Some(file) = self.file_of(event) else {
            return;
        };
        let volume = self.volumes.of(event.group());
        self.player.play(Heard::Event(event), &file, volume);
    }

    pub(super) fn play_file(&mut self, file: &Path) {
        let volume = self.volumes.of(Group::Notifications);
        self.player
            .play(Heard::File(file.to_path_buf()), file, volume);
    }

    fn file_of(&self, event: EventId) -> Option<PathBuf> {
        let chosen = self.effective.0.get(&event)?;
        self.placement
            .file_to_play(&self.folder, Slot::Main(event), &chosen.source)
    }

    fn cuts_of(&self, event: EventId) -> Option<Cuts<PathBuf>> {
        let chosen = self.effective.0.get(&event)?;
        let variants = chosen.variants.as_ref().and_then(|variants| {
            let placed = variants.try_map(|cut, source| {
                self.placement
                    .file_to_play(&self.folder, Slot::Variant(event, cut), source)
                    .ok_or(())
            });
            placed.ok()
        });
        variants.or_else(|| Some(Cuts::single(self.file_of(event)?)))
    }

    fn applied_chosen(&self, event: EventId, theme: &str) -> Option<&Chosen> {
        self.effective
            .0
            .get(&event)
            .filter(|chosen| chosen.theme == theme)
    }

    pub(super) fn applied_file(&self, event: EventId, theme: &str) -> Option<PathBuf> {
        let chosen = self.applied_chosen(event, theme)?;
        self.placement
            .file_to_play(&self.folder, Slot::Main(event), &chosen.source)
            .filter(|file| file.exists())
    }

    #[must_use]
    pub(super) fn with_applied_files(
        &self,
        event: EventId,
        theme: &str,
        cuts: &Cuts<Source>,
    ) -> Cuts<Source> {
        if self.applied_chosen(event, theme).is_none() {
            return cuts.clone();
        }
        let Ok(local) = cuts.try_map(|cut, source| {
            let placed = self
                .placement
                .file_to_play(&self.folder, Slot::Variant(event, cut), source)
                .filter(|file| file.exists());
            Ok::<Source, Infallible>(placed.map_or_else(|| source.clone(), Source::Installed))
        });
        local
    }

    pub(super) fn start_next(&mut self) {
        if !self.applying.is_empty() {
            return;
        }
        while let Some(change) = self.waiting.pop_front() {
            let (choice, writes, reply) = match self.wanted(change) {
                Ok(wanted) => wanted,
                Err((error, reply)) => {
                    reply.err(error);
                    continue;
                }
            };
            let effective = choice.effective(&self.catalog);
            self.busy = self
                .placement
                .to_fetch(&effective)
                .into_iter()
                .map(|missing| missing.slot.event())
                .collect();
            self.publish();
            let job = Job {
                folder: self.folder.clone(),
                before: self.placement.clone(),
                effective,
            };
            self.applying.spawn(async move {
                let placement = folder::applied(job, settings_written(writes)).await;
                Applied {
                    choice,
                    placement,
                    reply,
                }
            });
            return;
        }
    }

    async fn finished(&mut self, applied: Applied) {
        self.busy.clear();
        let answer = match applied.placement {
            Ok(placement) => {
                self.placement = placement;
                self.choice = applied.choice;
                self.effective = self.choice.effective(&self.catalog);
                Ok(json!({}))
            }
            Err(error) => {
                log::info!("sounds: {}", error.msg);
                Err(error)
            }
        };
        if let Some(reply) = applied.reply {
            reply.send(answer);
        }
        let folder = self.folder.clone();
        match tokio::task::spawn_blocking(move || folder::bytes_on_disk(&folder)).await {
            Ok(bytes) => self.bytes = bytes,
            Err(error) => log::warn!("measuring the sounds: {error}"),
        }
        self.publish();
        self.tell_clicks();
        self.start_next();
    }

    async fn catalog_changed(&mut self) {
        let Some(dir) = self.catalog_dir.clone() else {
            return;
        };
        match tokio::task::spawn_blocking(move || Catalog::read(&dir)).await {
            Ok(catalog) => self.catalog = catalog,
            Err(error) => return log::warn!("reading the sound themes: {error}"),
        }
        self.effective = self.choice.effective(&self.catalog);
        self.publish_catalog();
        self.publish();
        if self.ctx.acting().is_ok()
            && !self
                .waiting
                .iter()
                .any(|change| matches!(change, Change::Reconcile))
        {
            self.waiting.push_back(Change::Reconcile);
            self.start_next();
        }
    }

    fn previewed(&mut self, fetched: super::preview::Fetched) {
        if let Some((file, group)) = self.previews.finished(fetched) {
            self.player.preview(&file, self.volumes.of(group));
        }
    }

    fn usb_heard(&mut self, read: &[Uevent]) {
        let Some(plugged) = usb::plugged(read) else {
            return;
        };
        if let Some(event) = self.usb.heard(plugged, Instant::now(), util::time_asleep()) {
            self.play(event);
        }
    }

    fn publish_catalog(&self) {
        self.ctx.state("sounds.catalog", self.catalog.listing());
    }

    pub(super) fn publish(&self) {
        let busy: Vec<&str> = self.busy.iter().map(|event| event.as_str()).collect();
        self.ctx.state(
            "sounds",
            json!({
                "theme": self.choice.theme,
                "volumes": self.volumes.as_json(),
                "picks": self.choice.picks_json(),
                "effective": self.effective.as_json(),
                "defaults": self.choice.defaults(&self.catalog).as_json(),
                "busy": busy,
                "bytes": self.bytes,
            }),
        );
    }

    pub(super) fn forget_clicks_told(&mut self) {
        self.clicks_told = None;
    }

    pub(super) fn tell_clicks(&mut self) {
        let events = [EventId::named(KEY_PRESS), EventId::named(POINTER_CLICK)];
        let [key, click] = events.map(|event| self.cuts_of(event));
        let told = ClicksTold {
            said: json!({"key": key, "click": click, "volume": self.volumes.of(Group::System)}),
            chosen: events.map(|event| self.effective.0.get(&event).cloned()),
        };
        if self.clicks_told.as_ref() == Some(&told) {
            return;
        }
        if !self.ctx.hub.tell("clicks", "clicks.set", told.said.clone()) {
            log::debug!("sounds: no clicks module to tell");
        }
        self.clicks_told = Some(told);
    }
}

async fn settings_written(writes: Vec<SettingsWrite>) -> Result<(), CmdError> {
    if writes.is_empty() {
        return Ok(());
    }
    let written = tokio::task::spawn_blocking(move || {
        let path = settings_file::settings_path();
        for write in &writes {
            let entries: Vec<(&str, Entry)> = write
                .entries
                .iter()
                .map(|(key, entry)| (key.as_str(), entry.clone()))
                .collect();
            settings_file::update_table(&path, write.table, &entries)?;
        }
        Ok::<(), settings_file::SettingsError>(())
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))?;
    written.map_err(|error| CmdError::new("failed", error.to_string()))
}

async fn usb_messages(uevents: Option<&Uevents>) -> io::Result<Vec<Uevent>> {
    match uevents {
        Some(uevents) => uevents.messages_carrying(uevent::USB).await,
        None => future::pending().await,
    }
}
