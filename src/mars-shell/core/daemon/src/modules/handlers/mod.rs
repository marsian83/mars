mod choices;
mod commands;
mod defaults_watch;
mod mime_apps_list;
mod offer;
mod opening;
mod roles;
mod search_path;
mod terminals;
#[cfg(test)]
mod tests;
mod uri_opener;

use std::future;
use std::io;
use std::sync::{Arc, Mutex as StdMutex};

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::Instant;

use super::files::mime::MimeDb;
use super::spawn;
use crate::args;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::viewer;
use crate::util::desktop;
use crate::util::sleep_until;
use commands::Read;
use defaults_watch::{DefaultsWatch, Settling};
pub use offer::{Fallback, Offer, raise as raise_install_offer};
use opening::{Launch, NO_APP, OpenRequest};
use search_path::SearchPath;
pub use terminals::ChosenTerminal;
pub use uri_opener::{AppOpening, Opening, no_app_or_file_manager};

const DEFAULTS: &str = "handlers.defaults";
const PROMPT_CANCEL: &str = "prompt.cancel";

pub struct Handlers;

impl Module for Handlers {
    fn id(&self) -> &'static str {
        "handlers"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(DEFAULTS.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let writes = Arc::new(Mutex::new(()));
            let wrote = Arc::new(Notify::new());
            let terminal = Arc::new(StdMutex::new(ChosenTerminal::default()));
            let mut followed = ctx
                .hub
                .subscribed(DEFAULTS)
                .expect("the module declares its topic before it runs");
            let mut watch = None;
            let mut settling = Settling::default();
            let mut reading: Option<JoinHandle<Result<Value, CmdError>>> = None;
            if *followed.borrow_and_update() {
                watch = start_watching();
                settling.at_once(Instant::now());
            }
            loop {
                tokio::select! {
                    changed = followed.changed() => {
                        changed?;
                        settling = Settling::default();
                        watch = None;
                        if *followed.borrow_and_update() {
                            watch = start_watching();
                            settling.at_once(Instant::now());
                        }
                    }
                    changed = next_change(watch.as_mut()) => {
                        if let Err(error) = changed {
                            log::warn!("handlers: watching the default apps: {error}");
                            watch = None;
                        }
                        settling.changed(Instant::now());
                    }
                    () = wrote.notified() => {
                        if *followed.borrow() {
                            if watch.is_none() {
                                watch = start_watching();
                            }
                            settling.at_once(Instant::now());
                        }
                    }
                    () = sleep_until(settling.due()), if reading.is_none() => {
                        settling = Settling::default();
                        let terminal = Arc::clone(&terminal);
                        let read = move || read_defaults(&terminal);
                        reading = Some(tokio::task::spawn_blocking(read));
                    }
                    read = finished(reading.as_mut()) => {
                        reading = None;
                        publish(&ctx, read);
                    }
                    cmd = ctx.cmd() => start_answering(&ctx, cmd, &writes, &wrote),
                }
            }
        })
    }
}

fn start_watching() -> Option<DefaultsWatch> {
    DefaultsWatch::start()
        .inspect_err(|error| log::warn!("handlers: watching the default apps: {error}"))
        .ok()
}

async fn next_change(watch: Option<&mut DefaultsWatch>) -> io::Result<()> {
    match watch {
        Some(watch) => watch.changed().await,
        None => future::pending().await,
    }
}

async fn finished<T>(reading: Option<&mut JoinHandle<T>>) -> Result<T, JoinError> {
    match reading {
        Some(reading) => reading.await,
        None => future::pending().await,
    }
}

fn read_defaults(terminal: &StdMutex<ChosenTerminal>) -> Result<Value, CmdError> {
    let read = read_now()?;
    let chosen = terminal
        .lock()
        .map_or_else(|_| terminals::chosen_entry(), |mut kept| kept.entry());
    Ok(read.defaults(chosen.map(|(id, _)| id).as_deref()))
}

fn publish(ctx: &Ctx, read: Result<Result<Value, CmdError>, JoinError>) {
    match read {
        Ok(Ok(defaults)) => ctx.state(DEFAULTS, defaults),
        Ok(Err(error)) => log::warn!("handlers: reading the default apps: {}", error.msg),
        Err(error) => log::warn!("handlers: reading the default apps: {error}"),
    }
}

#[derive(Clone, Copy)]
enum Verb {
    List,
    All,
    Open,
    NewWindow,
    SetDefault,
    SetRole,
}

impl Verb {
    fn of(verb: &str) -> Option<Verb> {
        match verb {
            "handlers.list" => Some(Verb::List),
            "handlers.all" => Some(Verb::All),
            "handlers.open" => Some(Verb::Open),
            "handlers.new_window" => Some(Verb::NewWindow),
            "handlers.set_default" => Some(Verb::SetDefault),
            "handlers.set_role" => Some(Verb::SetRole),
            _ => None,
        }
    }

    fn acts(self) -> bool {
        matches!(
            self,
            Verb::Open | Verb::NewWindow | Verb::SetDefault | Verb::SetRole
        )
    }

    fn writes(self) -> bool {
        matches!(self, Verb::Open | Verb::SetDefault | Verb::SetRole)
    }
}

fn start_answering(ctx: &Ctx, cmd: Cmd, writes: &Arc<Mutex<()>>, wrote: &Arc<Notify>) {
    if cmd.verb == PROMPT_CANCEL {
        return put_away_offer(ctx, cmd);
    }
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
    let hub = ctx.hub.clone();
    let writes = verb.writes().then(|| Arc::clone(writes));
    let wrote = Arc::clone(wrote);
    ctx.spawn(async move {
        let held = match &writes {
            Some(writes) => Some(Arc::clone(writes).lock_owned().await),
            None => None,
        };
        let answer = tokio::task::spawn_blocking(move || answered_holding(held, verb, &args))
            .await
            .unwrap_or_else(|error| Err(CmdError::new("failed", error.to_string())));
        if writes.is_some() && answer.is_ok() {
            wrote.notify_one();
        }
        reply.send(carried_out(&hub, answer).await);
    });
}

async fn carried_out(hub: &Hub, answer: Result<Answer, CmdError>) -> Result<Value, CmdError> {
    match answer {
        Ok(Answer::Done(value)) => Ok(value),
        Ok(Answer::Opening {
            launches,
            token,
            order,
        }) => start(hub, &launches, token.as_deref(), order.as_deref()).await,
        Ok(Answer::Offered {
            offer,
            otherwise,
            launches,
            token,
            order,
        }) => {
            if !offer::raise(hub, &offer, Fallback::Nothing) {
                return Err(otherwise);
            }
            let mut started = start(hub, &launches, token.as_deref(), order.as_deref()).await?;
            started["offered"] = json!(offer.app);
            Ok(started)
        }
        Ok(Answer::NewWindow { app, action, token }) => {
            spawn::start_app_action(hub, &app, action.as_deref(), token.as_deref())
                .await
                .map(|()| json!({"app": app}))
        }
        Err(error) => Err(error),
    }
}

enum Answer {
    Done(Value),
    Opening {
        launches: Vec<Launch>,
        token: Option<String>,
        order: Option<String>,
    },
    Offered {
        offer: Offer,
        otherwise: CmdError,
        launches: Vec<Launch>,
        token: Option<String>,
        order: Option<String>,
    },
    NewWindow {
        app: String,
        action: Option<String>,
        token: Option<String>,
    },
}

fn put_away_offer(ctx: &Ctx, cmd: Cmd) {
    match args::filled_text(&cmd.args, "id") {
        Ok(id) => {
            ctx.hub.prompt_remove(id);
            cmd.reply.ok(json!({}));
        }
        Err(error) => cmd.reply.err(error),
    }
}

fn answered_holding(
    held: Option<OwnedMutexGuard<()>>,
    verb: Verb,
    request: &Value,
) -> Result<Answer, CmdError> {
    let answered = answer(verb, request);
    drop(held);
    answered
}

fn read_now() -> Result<Read, CmdError> {
    Read::now(
        SearchPath::from_env(),
        desktop::installed_apps(),
        MimeDb::load(),
    )
    .map_err(|error| CmdError::new("failed", error.to_string()))
}

#[must_use]
pub fn chosen_terminal() -> Option<(String, Option<String>)> {
    terminals::chosen_entry()
}

pub fn default_opening(uri: &str) -> Result<Opening, CmdError> {
    uri_opener::default_opening(&read_now()?, uri)
}

fn answer(verb: Verb, request: &Value) -> Result<Answer, CmdError> {
    let read = read_now()?;
    match verb {
        Verb::List => Ok(Answer::Done(read.list(args::filled_text(request, "mime")?))),
        Verb::All => Ok(Answer::Done(read.all())),
        Verb::Open => open_or_offer(&read, request),
        Verb::NewWindow => {
            let mime = args::filled_text(request, "mime")?;
            let (_, choices) = read.opening_choices(mime);
            let app = choices
                .default
                .ok_or_else(|| CmdError::new(NO_APP, format!("no app opens {mime}")))?;
            let entry = read
                .apps
                .entry(&app)
                .ok_or_else(|| CmdError::not_found(format!("no app {app}")))?;
            Ok(Answer::NewWindow {
                action: spawn::new_window_action(entry).map(String::from),
                token: args::optional_text(request, "token")?
                    .filter(|token| !token.is_empty())
                    .map(String::from),
                app,
            })
        }
        Verb::SetDefault => {
            let mime = args::filled_text(request, "mime")?;
            read.set_default(mime, args::filled_text(request, "app")?)?;
            Ok(Answer::Done(json!({})))
        }
        Verb::SetRole => {
            let role = args::filled_text(request, "role")?;
            read.set_role(role, args::filled_text(request, "app")?)?;
            Ok(Answer::Done(json!({})))
        }
    }
}

fn open_or_offer(read: &Read, request: &Value) -> Result<Answer, CmdError> {
    let token = args::optional_text(request, "token")?.map(String::from);
    let order = args::optional_text(request, "order")?.map(String::from);
    let parsed = OpenRequest::parse(request)?;
    if !parsed.offer || parsed.app.is_some() {
        let launches = opening::launches(read, parsed)?;
        return Ok(Answer::Opening {
            launches,
            token,
            order,
        });
    }
    let sorted = opening::sorted(read, &parsed.paths)?;
    if sorted.all_open() {
        return Ok(Answer::Opening {
            launches: sorted.launches,
            token,
            order,
        });
    }
    let otherwise = sorted.no_app();
    match sorted.offer(&read.types) {
        Some(offer) => Ok(Answer::Offered {
            offer,
            otherwise,
            launches: sorted.launches,
            token,
            order,
        }),
        None => Err(otherwise),
    }
}

async fn start(
    hub: &Hub,
    launches: &[Launch],
    token: Option<&str>,
    order: Option<&str>,
) -> Result<Value, CmdError> {
    let mut launched = Vec::new();
    for launch in launches {
        if launch.app == viewer::DESKTOP_ID {
            let shown = json!({"paths": launch.paths, "order": order, "token": token});
            hub.tell("viewer", "viewer.show", shown);
        } else {
            spawn::start_app_with_files(hub, &launch.app, &launch.paths, token).await?;
        }
        launched.push(json!({"app": launch.app, "count": launch.paths.len()}));
    }
    Ok(json!({"launched": launched}))
}
