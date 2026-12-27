mod added_entry;
mod autostart_file;
mod commands;
mod entries_watch;
mod found;
mod generator_env;
mod listed;
mod mars_app_by_name;
mod places;
#[cfg(test)]
mod tests;
mod would_start;

use std::future;
use std::io;
use std::sync::Arc;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OwnedMutexGuard, mpsc};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::Instant;

use crate::args;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::desktop;
use crate::util::user_manager::UserManager;
use crate::util::{finished, sleep_until, xdg};
use entries_watch::{EntriesWatch, QUIET};
use places::Places;

const ENTRIES: &str = "startup.entries";

pub struct Startup;

impl Module for Startup {
    fn id(&self) -> &'static str {
        "startup"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(ENTRIES.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            if ctx.acting().is_ok() {
                added_entries_name_mars_app_by_name().await?;
            }
            let writes = Arc::new(Mutex::new(()));
            let (back, mut backs) = mpsc::unbounded_channel();
            let mut followed = ctx
                .hub
                .subscribed(ENTRIES)
                .expect("the module declares its topic before it runs");
            let mut known = Known::default();
            let mut watch: Option<EntriesWatch> = None;
            let mut reading: Option<JoinHandle<Result<Read, CmdError>>> = None;
            let mut reload_wanted = false;
            let mut reloading: Option<JoinHandle<()>> = None;
            let mut due = (*followed.borrow_and_update()).then(Instant::now);
            loop {
                tokio::select! {
                    changed = followed.changed() => {
                        changed?;
                        known.forget();
                        watch = None;
                        due = (*followed.borrow_and_update()).then(Instant::now);
                    }
                    changed = next_change(watch.as_mut()) => {
                        if let Err(error) = changed {
                            log::warn!("startup: watching the autostart folders: {error}");
                            watch = None;
                        }
                        due.get_or_insert_with(|| Instant::now() + QUIET);
                    }
                    () = sleep_until(due), if reading.is_none() => {
                        due = None;
                        reading = Some(entries_read_in_background(&known));
                    }
                    read = finished(reading.as_mut()) => {
                        reading = None;
                        if took_read(&ctx, *followed.borrow(), &mut known, &mut watch, read) {
                            due = Some(Instant::now());
                        }
                    }
                    Some(came) = backs.recv() => {
                        if known.came_back(came) {
                            reload_wanted = true;
                            due = (*followed.borrow()).then(Instant::now).or(due);
                        }
                    }
                    () = future::ready(()), if reload_wanted && reloading.is_none() => {
                        reload_wanted = false;
                        reloading = Some(ctx.spawn(regenerate()));
                    }
                    reloaded = finished(reloading.as_mut()) => {
                        reloading = None;
                        known.reloaded(reloaded);
                    }
                    cmd = ctx.cmd() => start_answering(&ctx, cmd, &known, &writes, &back),
                }
            }
        })
    }
}

async fn added_entries_name_mars_app_by_name() -> Result<(), JoinError> {
    let user = xdg::config().join(places::AUTOSTART);
    tokio::task::spawn_blocking(move || {
        mars_app_by_name::added_entries_name_mars_app_by_name(&user);
    })
    .await
}

fn entries_read_in_background(known: &Known) -> JoinHandle<Result<Read, CmdError>> {
    let places = known.places.clone();
    let generation = known.generation;
    tokio::task::spawn_blocking(move || read_entries(places, generation))
}

fn took_read(
    ctx: &Ctx,
    followed: bool,
    known: &mut Known,
    watch: &mut Option<EntriesWatch>,
    read: Result<Result<Read, CmdError>, JoinError>,
) -> bool {
    let read = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => {
            log::warn!("startup: listing: {}", error.msg);
            return false;
        }
        Err(error) => {
            log::warn!("startup: listing: {error}");
            return false;
        }
    };
    known.learn(read.generation, &read.places);
    if !followed {
        return false;
    }
    let moved = if let Some(watch) = watch.as_mut() {
        watch.follow(&read.places)
    } else {
        *watch = start_watching(&read.places, &ctx.hub);
        watch.is_some()
    };
    ctx.state(ENTRIES, read.entries);
    moved
}

impl Known {
    fn came_back(&mut self, came: Back) -> bool {
        match came {
            Back::Learned { generation, places } => {
                self.learn(generation, &places);
                false
            }
            Back::Changed => true,
        }
    }

    fn reloaded(&mut self, reloaded: Result<(), JoinError>) {
        if let Err(error) = reloaded {
            log::warn!("startup: reloading the user manager: {error}");
        }
        self.forget();
    }
}

#[derive(Default)]
struct Known {
    generation: u64,
    places: Option<Arc<Places>>,
}

impl Known {
    fn forget(&mut self) {
        self.generation += 1;
        self.places = None;
    }

    fn learn(&mut self, generation: u64, places: &Arc<Places>) {
        if generation == self.generation && self.places.is_none() {
            self.places = Some(Arc::clone(places));
        }
    }
}

enum Back {
    Learned {
        generation: u64,
        places: Arc<Places>,
    },
    Changed,
}

struct Read {
    generation: u64,
    places: Arc<Places>,
    entries: Value,
}

fn places_now(known: Option<Arc<Places>>) -> Result<(Arc<Places>, bool), CmdError> {
    if let Some(places) = known {
        return Ok((places, false));
    }
    let places =
        Places::of_user_manager().map_err(|error| CmdError::new("failed", error.to_string()))?;
    Ok((Arc::new(places), true))
}

fn read_entries(known: Option<Arc<Places>>, generation: u64) -> Result<Read, CmdError> {
    let (places, _) = places_now(known)?;
    let entries = commands::list(&places, &desktop::installed_apps());
    Ok(Read {
        generation,
        places,
        entries,
    })
}

fn start_watching(places: &Places, hub: &Hub) -> Option<EntriesWatch> {
    EntriesWatch::start(places, hub)
        .inspect_err(|error| log::warn!("startup: watching the autostart folders: {error}"))
        .ok()
}

async fn next_change(watch: Option<&mut EntriesWatch>) -> io::Result<()> {
    match watch {
        Some(watch) => watch.changed().await,
        None => future::pending().await,
    }
}

async fn regenerate() {
    let reloaded = match UserManager::shared().await {
        Ok(manager) => manager.reload().await,
        Err(error) => Err(error),
    };
    if let Err(error) = reloaded {
        log::warn!("startup: reloading the user manager: {error}");
    }
}

#[derive(Clone, Copy)]
enum Verb {
    Apps,
    Set,
    SetApp,
    Add,
    Remove,
}

impl Verb {
    fn of(verb: &str) -> Option<Verb> {
        match verb {
            "startup.apps" => Some(Verb::Apps),
            "startup.set" => Some(Verb::Set),
            "startup.set_app" => Some(Verb::SetApp),
            "startup.add" => Some(Verb::Add),
            "startup.remove" => Some(Verb::Remove),
            _ => None,
        }
    }

    fn acts(self) -> bool {
        matches!(self, Verb::Set | Verb::SetApp | Verb::Add | Verb::Remove)
    }
}

struct Answered {
    value: Value,
    changed: bool,
    learned: Option<Arc<Places>>,
}

fn start_answering(
    ctx: &Ctx,
    cmd: Cmd,
    known: &Known,
    writes: &Arc<Mutex<()>>,
    back: &mpsc::UnboundedSender<Back>,
) {
    let Some(verb) = Verb::of(&cmd.verb) else {
        let error = CmdError::unknown(format!("no command {}", cmd.verb));
        return cmd.reply.err(error);
    };
    if verb.acts()
        && let Err(error) = ctx.acting()
    {
        return cmd.reply.err(error);
    }
    let Cmd { args, reply, .. } = cmd;
    let writes = verb.acts().then(|| Arc::clone(writes));
    let places = known.places.clone();
    let generation = known.generation;
    let back = back.clone();
    ctx.spawn(async move {
        let held = match writes {
            Some(writes) => Some(writes.lock_owned().await),
            None => None,
        };
        let answered =
            tokio::task::spawn_blocking(move || answered_holding(held, verb, &args, places))
                .await
                .unwrap_or_else(|error| Err(CmdError::new("failed", error.to_string())));
        let answered = answered.map(|answered| {
            if let Some(places) = answered.learned {
                back.send(Back::Learned { generation, places }).ok();
            }
            if answered.changed {
                back.send(Back::Changed).ok();
            }
            answered.value
        });
        reply.send(answered);
    });
}

fn answered_holding(
    held: Option<OwnedMutexGuard<()>>,
    verb: Verb,
    request: &Value,
    known: Option<Arc<Places>>,
) -> Result<Answered, CmdError> {
    let answered = answer(verb, request, known);
    drop(held);
    answered
}

fn on_asked(request: &Value) -> Result<bool, CmdError> {
    request
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("on: true or false".into()))
}

fn answer(verb: Verb, request: &Value, known: Option<Arc<Places>>) -> Result<Answered, CmdError> {
    let (places, fresh) = places_now(known)?;
    let apps = desktop::installed_apps();
    let (value, changed) = match verb {
        Verb::Apps => (commands::apps(&places, &apps), false),
        Verb::Set => {
            let id = args::filled_text(request, "id")?;
            let changed = commands::set(&places, &apps, id, on_asked(request)?)?;
            (json!({}), changed)
        }
        Verb::SetApp => {
            let app = args::filled_text(request, "app")?;
            let changed = commands::set_app(&places, &apps, app, on_asked(request)?)?;
            (json!({}), changed)
        }
        Verb::Add => (
            commands::add(&places, &apps, args::filled_text(request, "app")?)?,
            true,
        ),
        Verb::Remove => {
            commands::remove(&places, &apps, args::filled_text(request, "id")?)?;
            (json!({}), true)
        }
    };
    Ok(Answered {
        value,
        changed,
        learned: fresh.then_some(places),
    })
}
