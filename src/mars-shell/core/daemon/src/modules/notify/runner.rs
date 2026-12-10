use std::collections::HashSet;
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::Instant as TokioInstant;

use super::bus::{self, Bus, Request, Serving};
use super::center::{Asking, Center, Out};
use super::dnd_file;
use super::note::{self, Call, Note, NoteError, Parsed, Picture, Sound};
use super::picture;
use super::quiet::Quieters;
use super::row::row;
use crate::module::Ctx;
use crate::options::Profile;
use crate::util;
use crate::util::clipboard;
use crate::util::desktop;
use crate::util::file_mode::set_mode;

const CENTER_SURFACE: &str = "notifications";
const PICTURES_DIR_MODE: u32 = 0o700;
const DND_AS_SAVED: &str = "saved";
const GAMEMODE_TOPIC: &str = "gamemode";
const ARRANGEMENT_TOPIC: &str = "arrangement";
const DND_END_RECHECK: Duration = Duration::from_mins(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerState {
    Starting,
    Owned,
    Lost,
}

impl ServerState {
    fn as_str(self) -> &'static str {
        match self {
            ServerState::Starting => "starting",
            ServerState::Owned => "owned",
            ServerState::Lost => "lost",
        }
    }
}

pub(super) struct Runner {
    pub(super) ctx: Ctx,
    quieters: Quieters,
    bus: Bus,
    server: ServerState,
    pub(super) center: Center,
    pictures_dir: PathBuf,
    pictures_written: HashSet<PathBuf>,
    pictures_serial: u64,
    center_shown: bool,
    pub(super) dnd_from: String,
    pub(super) dnd_until: Option<u64>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx, quieters: Quieters) -> anyhow::Result<Runner> {
        let (dnd, dnd_until) = dnd_file::load(util::now_whole_s());
        ctx.state(
            "notify",
            json!({"dnd": dnd, "dnd_until": dnd_until, "server": ServerState::Starting.as_str(), "dnd_from": DND_AS_SAVED}),
        );
        let bus = bus::start(serving(&ctx)).await?;
        let pictures_dir = ctx.opts.dir.join("notify");
        fs::create_dir_all(&pictures_dir)?;
        set_mode(&pictures_dir, PICTURES_DIR_MODE)?;
        Ok(Runner {
            quieters,
            server: if bus.owned {
                ServerState::Owned
            } else {
                ServerState::Lost
            },
            center: Center::new(dnd),
            bus,
            pictures_dir,
            pictures_written: HashSet::new(),
            pictures_serial: 0,
            center_shown: false,
            dnd_from: DND_AS_SAVED.into(),
            dnd_until,
            ctx,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        let mut holders = self.ctx.hub.follow(&[GAMEMODE_TOPIC, ARRANGEMENT_TOPIC]);
        self.hold_new_notes();
        self.center_shown = shown_rx.borrow().contains(CENTER_SURFACE);
        self.center.set_panel_open(self.center_shown);
        let mut name_lost = zbus::fdo::DBusProxy::new(&self.bus.conn)
            .await?
            .receive_name_lost()
            .await?;
        self.publish();
        loop {
            let due = self
                .center
                .next_deadline()
                .into_iter()
                .chain(self.dnd_end_check())
                .min()
                .map(TokioInstant::from_std);
            tokio::select! {
                request = self.bus.calls.recv() => match request {
                    Some(Request::Notify(call, reply)) => self.arrived(call, reply).await,
                    Some(Request::Close(id)) => {
                        let out = self.center.close_by_app(id, Instant::now());
                        self.apply(out).await;
                    }
                    None => anyhow::bail!("the D-Bus server stopped"),
                },
                () = util::sleep_until(due) => self.due().await,
                cmd = self.ctx.cmd() => self.command(cmd).await,
                changed = shown_rx.changed() => {
                    changed?;
                    let shown = shown_rx.borrow().contains(CENTER_SURFACE);
                    if shown != self.center_shown {
                        self.center_shown = shown;
                        self.center.set_panel_open(shown);
                    }
                }
                _ = holders.changed_topics() => self.hold_new_notes(),
                Some(signal) = name_lost.next() => self.name_lost(&signal),
            }
            self.publish();
            self.sweep_pictures().await;
        }
    }

    fn hold_new_notes(&mut self) {
        let for_a_game = self
            .ctx
            .hub
            .get(GAMEMODE_TOPIC)
            .and_then(|gamemode| gamemode.get("holds_notifications")?.as_bool())
            .unwrap_or(false);
        let while_mirroring = self
            .ctx
            .hub
            .get(ARRANGEMENT_TOPIC)
            .is_some_and(|arrangement| {
                arrangement["mirroring"] == true
                    && arrangement["choices"]["quiet_while_mirroring"] == true
            });
        self.center
            .set_holding_new_notes(for_a_game || while_mirroring);
    }

    fn name_lost(&mut self, signal: &zbus::fdo::NameLost) {
        if signal
            .args()
            .is_ok_and(|args| args.name().as_str() == self.bus.name)
        {
            log::warn!("notify: lost the bus name to another server");
            self.server = ServerState::Lost;
        }
    }

    async fn arrived(&mut self, call: Call, reply: oneshot::Sender<Result<u32, NoteError>>) {
        let key = note::sync_key(&call.hints);
        let id = self.center.ids.assign(call.replaces_id, key.as_deref());
        let parsed = note::parse(id, call, &desktop::installed_apps(), util::now_s());
        let Parsed { mut note, picture } = match parsed {
            Ok(parsed) => parsed,
            Err(malformed) => {
                log::warn!("notify: a malformed Notify: {malformed}");
                answer_caller(reply, Err(malformed));
                return;
            }
        };
        self.center.ids.make_live(id);
        answer_caller(reply, Ok(id));
        note.picture_file = self.picture_file(id, picture).await;
        self.notify(note, Asking::First, Instant::now()).await;
    }

    pub(super) async fn notify(&mut self, note: Note, asking: Asking, now: Instant) {
        let verdict = self.quieters.verdict(&note);
        let out = self.center.notify(note, asking, verdict, now);
        self.apply(out).await;
    }

    fn dnd_end_check(&self) -> Option<Instant> {
        let left = self.dnd_until?.saturating_sub(util::now_whole_s());
        Some(Instant::now() + Duration::from_secs(left).min(DND_END_RECHECK))
    }

    async fn end_timed_dnd(&mut self) {
        if self
            .dnd_until
            .is_some_and(|until| until <= util::now_whole_s())
        {
            self.dnd_until = None;
            self.dnd_from.clear();
            let out = self.center.set_dnd(false);
            self.apply(out).await;
        }
    }

    async fn due(&mut self) {
        self.end_timed_dnd().await;
        let now = Instant::now();
        let out = self.center.expire_due_toasts(now);
        self.apply(out).await;
        self.center.take_down_sent_replies(now);
        for note in self.center.due_waiting(now) {
            self.notify(note, Asking::Again, now).await;
        }
    }

    async fn picture_file(&mut self, id: u32, picture: Picture) -> Option<String> {
        let image = match picture {
            Picture::None => return None,
            Picture::ExistingFile(path) => return Some(path),
            Picture::Pixels(image) => image,
        };
        self.pictures_serial += 1;
        let path = self
            .pictures_dir
            .join(format!("{id}-{}.png", self.pictures_serial));
        let written_to = path.clone();
        let written =
            tokio::task::spawn_blocking(move || picture::write(&image, &written_to)).await;
        match written {
            Ok(Ok(())) => {
                let file = path.to_str().map(String::from);
                self.pictures_written.insert(path);
                file
            }
            Ok(Err(error)) => {
                log::warn!("notify: writing {}: {error}", path.display());
                None
            }
            Err(error) => {
                log::warn!("notify: writing {}: {error}", path.display());
                None
            }
        }
    }

    async fn sweep_pictures(&mut self) {
        let used: HashSet<PathBuf> = self
            .center
            .notes()
            .filter_map(|note| note.picture_file.as_ref().map(PathBuf::from))
            .collect();
        let unused: HashSet<PathBuf>;
        (self.pictures_written, unused) = mem::take(&mut self.pictures_written)
            .into_iter()
            .partition(|path| used.contains(path));
        for path in unused {
            if let Err(error) = tokio::fs::remove_file(&path).await {
                log::warn!("notify: removing {}: {error}", path.display());
            }
        }
    }

    pub(super) async fn apply(&self, out: Vec<Out>) {
        for effect in out {
            match effect {
                Out::Closed { id, reason } => self.bus.closed(id, reason.code()).await,
                Out::Invoked { id, key } => self.bus.invoked(id, &key).await,
                Out::Answered { verb, id, key } => self.answer(&verb, id, &key),
                Out::Replied { id, text } => self.bus.replied(id, &text).await,
                Out::Token { id, token } => self.bus.token(id, &token).await,
                Out::OsdWords(words) => {
                    self.ctx
                        .hub
                        .tell("osd", "osd.front", json!({ "words": words }));
                }
                Out::CopyToClipboard(code) => {
                    if self.ctx.acting().is_ok()
                        && let Err(error) = clipboard::copy_text(&code).await
                    {
                        log::warn!("notify: {error}");
                    }
                }
                Out::Sound(sound) => self.sound(&sound),
                Out::SaveDnd(on) => {
                    let until = self.dnd_until;
                    if let Err(error) =
                        tokio::task::spawn_blocking(move || dnd_file::save(on, until)).await
                    {
                        log::warn!("notify: saving Do Not Disturb: {error}");
                    }
                }
            }
        }
    }

    fn answer(&self, verb: &str, id: u32, key: &str) {
        let module = verb.split_once('.').map_or(verb, |(module, _)| module);
        if !self
            .ctx
            .hub
            .tell(module, verb, json!({"id": id, "key": key}))
        {
            log::info!("notify: no {module} module to hear what note {id} was answered");
        }
    }

    fn sound(&self, sound: &Sound) {
        let asked = match sound {
            Sound::Silent => return,
            Sound::Event(event) => json!({"event": event}),
            Sound::File(file) => json!({"file": file}),
        };
        if !self.ctx.hub.tell("sounds", "sounds.play", asked) {
            log::debug!("notify: no sounds module to play a note's sound");
        }
    }

    pub(super) fn publish(&self) {
        let history = &self.center.history_newest_first;
        let kept: HashSet<u32> = history.iter().map(|note| note.id).collect();
        self.ctx
            .list("notify.list", history.iter().map(row).collect());
        let toasts = self.center.toasts().map(|note| {
            if kept.contains(&note.id) {
                json!({"id": note.id.to_string()})
            } else {
                row(note)
            }
        });
        self.ctx.list("notify.toasts", toasts.collect());
        self.ctx.state(
            "notify",
            json!({"dnd": self.center.dnd, "dnd_until": self.dnd_until, "server": self.server.as_str(), "dnd_from": self.dnd_from}),
        );
    }
}

fn serving(ctx: &Ctx) -> Serving {
    if ctx.opts.profile == Profile::Live || ctx.opts.allow.contains(ctx.id) {
        Serving::TheDesktop
    } else {
        Serving::ItsOwnName
    }
}

fn answer_caller(reply: oneshot::Sender<Result<u32, NoteError>>, answer: Result<u32, NoteError>) {
    if reply.send(answer).is_err() {
        log::debug!("notify: a Notify caller left before its answer");
    }
}
