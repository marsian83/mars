use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::cover::Covers;
use super::hidden::EndpointPids;
use super::lyrics_lookup::{LyricsAnswer, LyricsLookup, Prefetch};
use super::mpris::{self, Event};
use super::players::{Arrival, Files, Players, Reading, Status};
use super::sent_position::SentPosition;
use super::silent_players::SilentPlayers;
use super::streams::Streams;
use super::surfaces::Surfaces;
use super::view::LyricsState;
use super::wave::{self, Pace, Wave};
use crate::module::Ctx;
use crate::options::Profile;
use crate::util::inotify::{self, Inotify};
use crate::util::saved_prefs::SavedPrefs;
use crate::util::xdg;
use crate::util::{mono, now_s, sleep_until};
use mars_fetch::http;

const TICK: Duration = Duration::from_secs(1);
pub(super) const PREFETCH_AFTER: Duration = Duration::from_secs(2);
const CHOICE_FILE_NAME: &str = "mars-media-player";
pub(super) const OFFSET_FILE_NAME: &str = "mars-media-offset.json";
pub(super) const WAVE_TOPIC: &str = "media.wave";

fn cache_dir() -> PathBuf {
    xdg::cache().join("mars-media")
}

fn prefs_file() -> PathBuf {
    xdg::state().join("mars/media.json")
}

pub(super) struct Watcher {
    pub(super) ctx: Ctx,
    pub(super) conn: zbus::Connection,
    pub(super) players: Players,
    pub(super) events: mpsc::UnboundedReceiver<Event>,
    pub(super) identities: HashMap<String, String>,
    pub(super) silent: SilentPlayers,
    pub(super) runtime: PathBuf,
    pub(super) cache: PathBuf,
    pub(super) http: Arc<dyn http::Http>,
    pub(super) sent: Option<SentPosition>,
    pub(super) surfaces: Surfaces,
    pub(super) lyrics: LyricsLookup,
    pub(super) prefetch: Option<Prefetch>,
    pub(super) answers_tx: mpsc::UnboundedSender<LyricsAnswer>,
    pub(super) answers_rx: mpsc::UnboundedReceiver<LyricsAnswer>,
    pub(super) last_skip: Option<Instant>,
    pub(super) wave: Wave,
    pub(super) streams: Streams,
    pub(super) pids: EndpointPids,
    pub(super) peek: Option<String>,
    pub(super) covers: Covers,
    pub(super) prefs: SavedPrefs,
    pub(super) music_wallpaper: Option<String>,
}

impl Watcher {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Watcher> {
        let runtime = if ctx.opts.profile == Profile::Live {
            mars_core_proto::paths::runtime_dir()
        } else {
            ctx.opts.dir.clone()
        };
        let conn = mpris::connected().await?;
        let (found, events) = mpris::watch(conn.clone()).await?;
        let mut players = Players::new(Files::in_dir(&runtime));
        players.start(found, mono());
        let (answers_tx, answers_rx) = mpsc::unbounded_channel();
        let cache = cache_dir();
        let covers = Covers::new(&cache, ctx.opts.profile);
        let prefs = SavedPrefs::load(&ctx.hub, "media.", prefs_file()).await;
        let streams = Streams::new(ctx.hub.clone());
        Ok(Watcher {
            ctx,
            conn,
            players,
            events,
            identities: HashMap::new(),
            silent: SilentPlayers::default(),
            runtime,
            cache,
            http: Arc::from(http::from_env()),
            sent: None,
            surfaces: Surfaces::default(),
            lyrics: LyricsLookup::default(),
            prefetch: None,
            answers_tx,
            answers_rx,
            last_skip: None,
            wave: Wave::default(),
            streams,
            pids: EndpointPids::default(),
            peek: None,
            covers,
            prefs,
            music_wallpaper: None,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        self.surfaces = Surfaces::of(&shown_rx.borrow());
        self.streams.follow(self.surfaces.panel);
        self.publish_lyrics_state("", LyricsState::None);
        self.settle().await;
        let choice_watch = Inotify::new()?;
        if let Err(e) = choice_watch.add(&self.runtime, inotify::dir_changes()) {
            log::warn!(
                "media: watching {} for the choice: {e}",
                self.runtime.display()
            );
        }
        let mut tick_at: Option<Instant> = None;
        loop {
            if self.surfaces.following() && self.chosen_is_playing() {
                tick_at.get_or_insert(Instant::now() + TICK);
            } else {
                tick_at = None;
            }
            self.run_wave();
            tokio::select! {
                event = self.events.recv() => {
                    let Some(event) = event else { anyhow::bail!("the session bus went away") };
                    self.take(event);
                    while let Ok(event) = self.events.try_recv() {
                        self.take(event);
                    }
                    self.settle().await;
                }
                changes = choice_watch.events() => {
                    let choice_changed = changes?
                        .iter()
                        .any(|change| change.name_text() == Some(CHOICE_FILE_NAME));
                    if choice_changed && self.players.choice_file() {
                        self.publish().await;
                    }
                }
                () = sleep_until(tick_at) => {
                    tick_at = None;
                    self.publish().await;
                }
                () = sleep_until(self.prefetch.as_ref().map(|p| p.at)) => self.publish().await,
                Some(answer) = self.answers_rx.recv() => self.lyrics_answered(answer),
                changed = shown_rx.changed() => {
                    changed?;
                    let surfaces = Surfaces::of(&shown_rx.borrow());
                    self.surfaces_changed(surfaces).await;
                }
                levels = self.wave.next_levels() => self.ctx.val(WAVE_TOPIC, json!(levels)),
                () = self.streams.changed() => self.publish().await,
                () = self.covers.finished() => self.publish().await,
                () = self.prefs.changed() => self.prefs.save_if_changed(&self.ctx.hub).await,
                cmd = self.ctx.cmd() => self.command(cmd).await,
            }
        }
    }

    async fn surfaces_changed(&mut self, surfaces: Surfaces) {
        if surfaces == self.surfaces {
            return;
        }
        self.surfaces = surfaces;
        if !surfaces.panel {
            self.peek = None;
        }
        self.streams.follow(surfaces.panel);
        self.publish().await;
    }

    fn run_wave(&mut self) {
        let drawn = self.surfaces.lock || (self.surfaces.panel && self.peek.is_none());
        let pace = if self.music_wallpaper.is_some() {
            Some(Pace::Beat)
        } else {
            drawn.then_some(Pace::Wave)
        };
        let wanted = pace.filter(|_| self.chosen_is_playing());
        match self.wave.run(wanted, &self.runtime, &self.ctx) {
            wave::Change::Silenced => self.ctx.val(WAVE_TOPIC, json!(wave::SILENT)),
            wave::Change::None => {}
        }
    }

    fn chosen_is_playing(&self) -> bool {
        self.players
            .get(&self.players.chosen)
            .is_some_and(|p| p.status == Status::Playing)
    }

    fn take(&mut self, event: Event) {
        let mono = mono();
        match event {
            Event::Appeared(player) => self.players.manage(player, Arrival::WhileRunning, mono),
            Event::Vanished(instance) => {
                self.identities.remove(&instance);
                self.silent.forget(&instance);
                self.pids.forget(&instance);
                self.players.vanished(&instance);
            }
            Event::Status(instance, status) => self.players.status(&instance, status, mono),
            Event::Metadata(instance, meta) => self.players.metadata(&instance, meta),
            Event::Can(instance, can) => self.players.can(&instance, can),
            Event::Seeked(instance, position) => {
                self.players.on_seeked(&instance, position, now_s());
            }
        }
    }

    pub(super) async fn asked_position(&mut self, instance: &str) -> Option<f64> {
        let asked = mpris::position(&self.conn, instance);
        self.silent.answer(instance, asked).await.flatten()
    }

    async fn settle(&mut self) {
        let touched = self.players.take_resample();
        for instance in &touched {
            let asked = self.asked_position(instance).await;
            self.players
                .position(instance, Reading::Asked(asked), now_s());
        }
        if !touched.is_empty() {
            self.players.save_clock();
        }
        self.publish().await;
    }
}
