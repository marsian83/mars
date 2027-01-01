use std::collections::HashSet;
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::time::Instant;

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant as TokioInstant;

use super::bus::{self, Bus, Request, Serving};
use super::center::{Asking, Center, Out};
use super::desktop_now::{self, DesktopNow};
use super::first_look::FirstLook;
use super::holds::Holds;
use super::hooked::{Hooked, ask_hooks};
use super::latest_code::LatestCode;
use super::night::Night;
use super::note::{self, Call, Note, NoteError, Parsed, Picture, Sound};
use super::origin::Origin;
use super::picture;
use super::published::{APPS_TOPIC, TOPIC};
use super::quiet::{self, Verdict};
use super::rules::{Passage, Rules};
use super::saved::{self, Saved};
use super::senders::{self, Senders, Sent};
use super::writer::{Disk, Writer};
use crate::hooks::{Hooks, NOTIFY_INCOMING};
use crate::module::Ctx;
use crate::modules::theme::trial::SettingsFiles;
use crate::options::Profile;
use crate::util;
use crate::util::clipboard;
use crate::util::desktop;
use crate::util::file_mode::set_mode;
use crate::util::wall_alarm::WallAlarm;

const CENTER_SURFACE: &str = "notifications";
const PICTURES_DIR_MODE: u32 = 0o700;
const DND_AS_SAVED: &str = "saved";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ServerState {
    Starting,
    Owned,
    Lost,
}

impl ServerState {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            ServerState::Starting => "starting",
            ServerState::Owned => "owned",
            ServerState::Lost => "lost",
        }
    }
}

pub(super) struct Runner {
    pub(super) ctx: Ctx,
    hooks: Hooks,
    hook_asks: mpsc::UnboundedSender<Hooked>,
    hook_answers: mpsc::UnboundedReceiver<Hooked>,
    bus: Bus,
    pub(super) server: ServerState,
    pub(super) center: Center,
    pictures_dir: PathBuf,
    pictures_written: HashSet<PathBuf>,
    pictures_at_hooks: HashSet<PathBuf>,
    pictures_serial: u64,
    center_shown: bool,
    pub(super) dnd_from: String,
    pub(super) settings: SettingsFiles,
    pub(super) alarm: WallAlarm,
    pub(super) senders: Senders,
    pub(super) apps_followed: watch::Receiver<bool>,
    pub(super) first_look: FirstLook,
    pub(super) desktop: Option<DesktopNow>,
    pub(super) writer: Writer,
    pub(super) a_choice_changed: bool,
    pub(super) latest_code: LatestCode,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx, hooks: Hooks, disk: Disk) -> anyhow::Result<Runner> {
        let writer = Writer::after_the_last_one(disk).await;
        let saved = Saved::load(&saved::file(), util::now_whole_s());
        ctx.state(
            TOPIC,
            json!({"dnd": saved.dnd, "dnd_until": saved.dnd_until, "server": ServerState::Starting.as_str(), "dnd_from": DND_AS_SAVED, "while_locked": 0}),
        );
        let settings = SettingsFiles::of(&ctx.opts.dir);
        let center = center_as_saved(saved, &settings);
        let apps_followed = ctx
            .hub
            .subscribed(APPS_TOPIC)
            .expect("the module declares its topic before it runs");
        let bus = bus::start(serving(&ctx)).await?;
        let pictures_dir = ctx.opts.dir.join("notify");
        fs::create_dir_all(&pictures_dir)?;
        set_mode(&pictures_dir, PICTURES_DIR_MODE)?;
        let (hook_asks, asked) = mpsc::unbounded_channel();
        let (answered, hook_answers) = mpsc::unbounded_channel();
        tokio::spawn(ask_hooks(hooks.clone(), asked, answered));
        Ok(Runner {
            hooks,
            hook_asks,
            hook_answers,
            server: if bus.owned {
                ServerState::Owned
            } else {
                ServerState::Lost
            },
            center,
            bus,
            pictures_dir,
            pictures_written: HashSet::new(),
            pictures_at_hooks: HashSet::new(),
            pictures_serial: 0,
            center_shown: false,
            dnd_from: DND_AS_SAVED.into(),
            settings,
            alarm: WallAlarm::new()?,
            senders: Senders::load(&senders::file()),
            apps_followed,
            first_look: FirstLook::default(),
            desktop: None,
            writer,
            a_choice_changed: false,
            latest_code: LatestCode::default(),
            ctx,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        let mut followed = self.ctx.hub.follow(&desktop_now::TOPICS);
        self.keep_time().await;
        self.follow_the_desktop().await;
        self.center_shown = shown_rx.borrow().contains(CENTER_SURFACE);
        let out = self.center.set_panel_open(self.center_shown);
        self.apply(out).await;
        self.list_the_chosen();
        self.publish();
        self.set_alarm()?;
        loop {
            let due = self.next_due();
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
                rang = self.alarm.rang_or_clock_set() => rang?,
                followed = self.apps_followed.changed() => followed?,
                cmd = self.ctx.cmd() => self.command(cmd).await,
                changed = shown_rx.changed() => {
                    changed?;
                    let shown = shown_rx.borrow().contains(CENTER_SURFACE);
                    if shown != self.center_shown {
                        self.center_shown = shown;
                        let out = self.center.set_panel_open(shown);
                        self.apply(out).await;
                    }
                }
                _ = followed.changed_topics() => {
                    if self.desktop_is_as_before() {
                        continue;
                    }
                    self.follow_the_desktop().await;
                }
                Some(hooked) = self.hook_answers.recv() => self.hook_answered(hooked).await,
                Some(signal) = self.bus.name_lost.next() => self.name_lost(&signal),
                () = self.writer.one_is_written() => continue,
            }
            let wall = self.wall_time();
            self.tell_time(&wall).await;
            self.publish();
            self.alarm.set(self.center.next_wall_change(&wall))?;
            self.sweep_pictures().await;
        }
    }

    fn next_due(&self) -> Option<TokioInstant> {
        self.center
            .next_deadline()
            .into_iter()
            .chain(self.senders.write_by())
            .chain(self.first_look.ends_at())
            .chain(self.latest_code.ends_at())
            .min()
            .map(TokioInstant::from_std)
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
        let replaces = self.center.ids.is_live(id);
        self.center.ids.make_live(id);
        answer_caller(reply, Ok(id));
        note.picture_file = self.picture_file(id, picture).await;
        if self.center.rules.passage(&note.origin) != Passage::Dropped {
            self.latest_code.heard(&note, util::now_s(), Instant::now());
        }
        if !replaces && !note.no_toast {
            self.count(&note.origin);
        }
        self.catch_up().await;
        self.notify(note, Asking::First, Instant::now()).await;
    }

    pub(super) async fn notify(&mut self, note: Note, asking: Asking, now: Instant) {
        let passage = self.center.rules.passage(&note.origin);
        if matches!(passage, Passage::Shown(_))
            && !self.first_look.is_over()
            && !note.origin.passes_every_quiet_time()
        {
            self.first_look.wait(note);
            return;
        }
        let event = quiet::hook_event(&note, asking == Asking::Again);
        let nowhere_to_show = matches!(passage, Passage::Dropped | Passage::OnlyListed);
        if !nowhere_to_show && self.hooks.wanted(&NOTIFY_INCOMING, &event) {
            let hooked = Hooked {
                note,
                asking,
                verdict: Verdict::NotShown,
                event,
            };
            if let Some(picture) = &hooked.note.picture_file {
                self.pictures_at_hooks.insert(PathBuf::from(picture));
            }
            self.hook_asks.send(hooked).ok();
            return;
        }
        let out = self.center.notify(note, asking, Verdict::NotShown, now);
        self.apply(out).await;
    }

    async fn hook_answered(&mut self, hooked: Hooked) {
        if let Some(picture) = &hooked.note.picture_file {
            self.pictures_at_hooks.remove(&PathBuf::from(picture));
        }
        if !self.center.ids.is_live(hooked.note.id) {
            return;
        }
        let out = self
            .center
            .notify(hooked.note, hooked.asking, hooked.verdict, Instant::now());
        self.apply(out).await;
    }

    pub(super) fn count(&mut self, origin: &Origin) {
        let Some(sender) = origin.sender() else {
            return;
        };
        let sent = Sent {
            key: &sender.key,
            name: &sender.name,
            icon: &sender.icon,
        };
        let today = self.wall_time().date();
        let choices = &self.center.rules.choices;
        self.senders
            .count(sent, today, Instant::now(), |key| choices.has(key));
    }

    pub(super) fn write_counts(&mut self) {
        let choices = &self.center.rules.choices;
        self.senders
            .forget_old(self.wall_time().date(), |key| choices.has(key));
        let text = self.senders.text_to_write();
        self.writer
            .write(senders::file(), move |file| senders::write(file, &text));
    }

    async fn due(&mut self) {
        let now = Instant::now();
        if self.senders.write_by().is_some_and(|by| by <= now) {
            self.write_counts();
        }
        if self.first_look.ends_at().is_some_and(|at| at <= now) {
            self.follow_the_desktop().await;
        }
        self.latest_code.forget_an_old_one(now);
        let mut out = self.center.expire_due_toasts(now);
        out.extend(self.center.settle_quiet(now));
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
            .chain(self.first_look.waiting())
            .filter_map(|note| note.picture_file.as_ref().map(PathBuf::from))
            .chain(self.pictures_at_hooks.iter().cloned())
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

    pub(super) async fn apply(&mut self, out: Vec<Out>) {
        for effect in out {
            match effect {
                Out::Closed { id, reason } => self.bus.closed(id, reason.code()).await,
                Out::Invoked { id, key } => self.bus.invoked(id, &key).await,
                Out::Answered { verb, id, key } => {
                    self.tell_poster(&verb, json!({"id": id, "key": key}));
                }
                Out::ToldClosed { verb, key, answer } => {
                    self.tell_poster(&verb, json!({"key": key, "answer": answer}));
                }
                Out::Replied { id, text } => self.bus.replied(id, &text).await,
                Out::Token { id, token } => self.bus.token(id, &token).await,
                Out::OsdWords(words) => {
                    self.ctx
                        .hub
                        .tell("osd", "osd.front", json!({ "words": words }));
                }
                Out::CopyToClipboard(code) => {
                    if self.ctx.acting().is_ok()
                        && let Err(error) = clipboard::copy_secret(&code).await
                    {
                        log::warn!("notify: {error}");
                    }
                }
                Out::Sound(sound) => self.sound(&sound),
                Out::Flash => {
                    self.ctx
                        .hub
                        .tell("accessibility", "accessibility.flash", json!({}));
                }
                Out::Save => {
                    let saved = self.center.saved();
                    self.a_choice_changed = true;
                    self.writer
                        .write(saved::file(), move |file| saved.write(file));
                }
            }
        }
    }

    fn tell_poster(&self, verb: &str, args: Value) {
        let module = verb.split_once('.').map_or(verb, |(module, _)| module);
        if !self.ctx.hub.tell(module, verb, args) {
            log::info!("notify: no {module} module to hear what became of its note");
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
}

fn center_as_saved(saved: Saved, settings: &SettingsFiles) -> Center {
    let chosen = settings.in_effect_or_default().notifications;
    let holds = Holds::new(
        saved.dnd,
        chosen.while_sharing,
        Night::saved(&chosen),
        saved.night_off_until,
    );
    let rules = Rules {
        holds,
        choices: saved.choices,
    };
    let mut center = Center::new(rules, saved.dnd_until);
    center.dnd_for = saved.dnd_for;
    center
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
