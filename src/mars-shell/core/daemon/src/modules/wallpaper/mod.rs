mod catalog;
mod child_process;
mod choosing;
mod depth_files;
mod depth_maps;
mod depth_shown;
mod download;
mod effects;
mod fit;
pub mod following;
mod kept_favourites;
mod moving;
mod names;
mod profile;
mod recolouring;
mod repo_listings;
mod saving;
mod scheme_collections;
mod setting;
mod shipped;
mod state;
mod thumbs;
mod yours;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::depth;
use crate::modules::theme::schemes::{self, SCHEMES_TOPIC};
use crate::modules::theme::trial::{Mode, SettingsFiles, TRIAL_FILE};
use crate::util;
use crate::util::inotify::{Event, Inotify, dir_changes};
use depth_maps::DepthMaps;
use effects::Effects;
pub use profile::{ProfileWallpaper, profile_picture, profile_wallpaper};
use repo_listings::RepoListings;
use scheme_collections::SchemeCollections;
use setting::{Change, Pick, Picked};
use state::{Busy, Publisher};
use thumbs::Thumbs;

const SET_TIMEOUT: Duration = Duration::from_mins(3);
const THUMB_TIMEOUT: Duration = Duration::from_mins(2);

pub struct Wallpaper;

impl Module for Wallpaper {
    fn id(&self) -> &'static str {
        "wallpaper"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("wallpaper".into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        match verb {
            "wallpaper.set" | "wallpaper.try" | "wallpaper.for_scheme" => Some(SET_TIMEOUT),
            "wallpaper.save" => Some(saving::SAVE_TIMEOUT),
            "wallpaper.thumb" => Some(THUMB_TIMEOUT),
            "wallpaper.choose" => None,
            _ => Some(DEFAULT_COMMAND_TIMEOUT),
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(served(ctx))
    }
}

async fn served(ctx: Ctx) -> anyhow::Result<()> {
    let source: Option<Arc<Path>> = schemes::source_dir().map(Arc::from);
    let files = SettingsFiles::of(&ctx.opts.dir);
    folders_tidied(&ctx, &files).await;
    let watched = SettingsWatch::added(&ctx)?;
    let mut depth_model = ctx.hub.follow(&[depth::TOPIC]);
    let mut listed_schemes = ctx.hub.follow(&[SCHEMES_TOPIC]);
    let (scheme_collections, kept_collections) =
        watch::channel(Arc::new(SchemeCollections::published(&ctx.hub)));
    let mut depth_maps = DepthMaps::new(depth_maps::may_run(&ctx).then(depth::model_file));
    let publisher = Publisher::new(&ctx, depth_maps.failed_for(), kept_collections);
    depth_maps.model_seen(depth::published_model_state(&ctx.hub));
    caught_up_and_shown(&mut depth_maps, &files, &publisher, Busy::Idle).await;
    let listings = Arc::new(RepoListings::default());
    let mut changes = Changes::new(publisher.clone(), Arc::clone(&listings));
    let mut answers = JoinSet::new();
    let mut thumbs = Thumbs::default();
    loop {
        let forget_shas_at = listings.forget_shas_at();
        tokio::select! {
            biased;
            _ = listed_schemes.changed_topics() => {
                scheme_collections.send_replace(Arc::new(SchemeCollections::published(&ctx.hub)));
                publisher.publish(changes.busy()).await;
            }
            Some(_) = changes.running.join_next(), if !changes.running.is_empty() => {
                changes.start_next(&ctx, source.as_ref()).await;
                depth_maps.caught_up(&files, changes.busy()).await;
            }
            Some(_) = answers.join_next(), if !answers.is_empty() => {}
            Some(made) = thumbs.running.join_next_with_id(), if !thumbs.running.is_empty() => {
                thumbs.reaped(made);
            }
            Some(named) = thumbs.naming.join_next(), if !thumbs.naming.is_empty() => {
                thumbs.named(named, &publisher.scheme_collections());
            }
            () = util::sleep_until(forget_shas_at) => listings.shas_forgotten().await,
            () = depth_maps.next_finished() => publisher.publish(changes.busy()).await,
            _ = depth_model.changed_topics() => {
                depth_maps.model_seen(depth::published_model_state(&ctx.hub));
                caught_up_and_shown(&mut depth_maps, &files, &publisher, changes.busy()).await;
            }
            events = watched.inotify.events() => {
                if watched.see_change(&events?) {
                    caught_up_and_shown(&mut depth_maps, &files, &publisher, changes.busy()).await;
                }
            }
            cmd = ctx.cmd() => {
                let answering = Answering {
                    publisher: &publisher,
                    listings: &listings,
                    answers: &mut answers,
                    thumbs: &mut thumbs,
                };
                let route = routed(&ctx, source.as_ref(), cmd, answering).await;
                changes.followed_up(&ctx, source.as_ref(), route).await;
            }
        }
    }
}

async fn caught_up_and_shown(
    depth_maps: &mut DepthMaps,
    files: &SettingsFiles,
    publisher: &Publisher,
    busy: Busy,
) {
    depth_maps.caught_up(files, busy).await;
    publisher.publish(busy).await;
}

async fn folders_tidied(ctx: &Ctx, files: &SettingsFiles) {
    repo_listings::old_collection_listings_removed();
    if ctx.acting().is_err() {
        return;
    }
    if moving::moved_out_of_the_repo(files).await {
        ctx.hub.tell("theme", "theme.apply", json!({}));
    }
    setting::unused_swept(files).await;
}

struct Changes {
    waiting: VecDeque<Cmd>,
    running: JoinSet<()>,
    publisher: Publisher,
    listings: Arc<RepoListings>,
}

impl Changes {
    fn new(publisher: Publisher, listings: Arc<RepoListings>) -> Changes {
        Changes {
            waiting: VecDeque::new(),
            running: JoinSet::new(),
            publisher,
            listings,
        }
    }

    fn busy(&self) -> Busy {
        if self.running.is_empty() {
            Busy::Idle
        } else {
            Busy::Working
        }
    }

    async fn followed_up(&mut self, ctx: &Ctx, source: Option<&Arc<Path>>, routed: Routed) {
        match routed {
            Routed::Queued(cmd) => self.added(ctx, source, cmd).await,
            Routed::Changed { cmd, answer } => {
                self.publisher.publish(self.busy()).await;
                cmd.reply.send(answer);
            }
            Routed::Answered => {}
        }
    }

    async fn added(&mut self, ctx: &Ctx, source: Option<&Arc<Path>>, cmd: Cmd) {
        self.waiting.push_back(cmd);
        if self.running.is_empty() {
            self.start_next(ctx, source).await;
        }
    }

    async fn start_next(&mut self, ctx: &Ctx, source: Option<&Arc<Path>>) {
        let Some(cmd) = self.waiting.pop_front() else {
            self.publisher.publish(Busy::Idle).await;
            return;
        };
        self.publisher.publish(Busy::Working).await;
        let ctx = ctx.clone();
        let source = source.map(Arc::clone);
        let publisher = self.publisher.clone();
        let listings = Arc::clone(&self.listings);
        self.running.spawn(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let change = Change {
                ctx: &ctx,
                source: source.as_deref(),
                files: &files,
                mode: if cmd.verb == "wallpaper.try" || cmd.args.get("try") == Some(&json!(true)) {
                    Mode::Try
                } else {
                    Mode::Save
                },
            };
            let scheme_collections = publisher.scheme_collections();
            let answer = if cmd.verb == "wallpaper.for_scheme" {
                let scheme = cmd
                    .args
                    .get("scheme")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                change
                    .picked_for_scheme(scheme, &scheme_collections, &listings)
                    .await
                    .map(|picked| match picked {
                        Picked::Changed { replaced } => {
                            json!({"wallpaper": "changed", "replaced": replaced})
                        }
                        Picked::Kept => json!({"wallpaper": "kept"}),
                    })
            } else {
                match Pick::from_args(&cmd.args) {
                    Ok(pick) => change
                        .picked(pick, &scheme_collections)
                        .await
                        .map(|()| json!({})),
                    Err(error) => Err(error),
                }
            };
            if let Err(error) = &answer {
                log::info!("{}: {}", cmd.verb, error.msg);
            }
            publisher.publish(Busy::Idle).await;
            cmd.reply.send(answer);
        });
    }
}

enum Routed {
    Queued(Cmd),
    Changed {
        cmd: Cmd,
        answer: Result<Value, CmdError>,
    },
    Answered,
}

struct Answering<'loop_state> {
    publisher: &'loop_state Publisher,
    listings: &'loop_state Arc<RepoListings>,
    answers: &'loop_state mut JoinSet<()>,
    thumbs: &'loop_state mut Thumbs,
}

async fn routed(
    ctx: &Ctx,
    source: Option<&Arc<Path>>,
    cmd: Cmd,
    answering: Answering<'_>,
) -> Routed {
    let answer = match cmd.verb.as_str() {
        "wallpaper.catalog" => {
            let listings = Arc::clone(answering.listings);
            let scheme_collections = answering.publisher.scheme_collections();
            answering
                .answers
                .spawn(catalog::answer(cmd, listings, scheme_collections));
            return Routed::Answered;
        }
        "wallpaper.choose" => {
            answering
                .answers
                .spawn(choosing::answer(ctx.hub.clone(), cmd));
            return Routed::Answered;
        }
        "wallpaper.save" => {
            if let Err(error) = ctx.acting() {
                cmd.reply.err(error);
            } else {
                answering.answers.spawn(saving::answer(cmd));
            }
            return Routed::Answered;
        }
        "wallpaper.thumb" => {
            answering.thumbs.ask(cmd, answering.listings, source);
            return Routed::Answered;
        }
        "wallpaper.follow" => {
            let scheme_collections = answering.publisher.scheme_collections();
            followed(ctx, source.map(Arc::as_ref), &scheme_collections, &cmd.args).await
        }
        "wallpaper.favourite" => favourite_changed(ctx, &cmd.args).await,
        "wallpaper.strength" => strength_changed(ctx, &cmd.args).await,
        "wallpaper.effects" => effects_changed(ctx, &cmd.args).await,
        "wallpaper.yours_remove" => your_picture_removed(ctx, &cmd.args).await,
        "wallpaper.reread" => Ok(json!({})),
        "wallpaper.set" | "wallpaper.try" => return queued(ctx, cmd),
        "wallpaper.for_scheme" if cmd.from.role.is_none() => return queued(ctx, cmd),
        "wallpaper.for_scheme" => {
            cmd.reply.err(CmdError::denied(
                "wallpaper.for_scheme is core's own (theme.try asks it)".into(),
            ));
            return Routed::Answered;
        }
        verb => {
            let error = CmdError::unknown(format!("no command {verb}"));
            cmd.reply.err(error);
            return Routed::Answered;
        }
    };
    Routed::Changed { cmd, answer }
}

fn queued(ctx: &Ctx, cmd: Cmd) -> Routed {
    if let Err(error) = ctx.acting() {
        cmd.reply.err(error);
        return Routed::Answered;
    }
    if cmd.verb != "wallpaper.for_scheme"
        && let Err(error) = Pick::from_args(&cmd.args)
    {
        cmd.reply.err(error);
        return Routed::Answered;
    }
    Routed::Queued(cmd)
}

async fn followed(
    ctx: &Ctx,
    source: Option<&Path>,
    collections: &SchemeCollections,
    args: &Value,
) -> Result<Value, CmdError> {
    ctx.acting()?;
    let on = args
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("on: true or false".into()))?;
    let changing = changing(ctx, args)?;
    changing.change().follow_set(on).await?;
    if on || following::shows_unwanted_recolour(source, &changing.files, collections).await? {
        ctx.hub.tell("theme", "theme.apply", json!({}));
    }
    Ok(json!({}))
}

async fn strength_changed(ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
    ctx.acting()?;
    let strength = setting::strength_of(args.get("value"))?
        .ok_or_else(|| CmdError::bad_request("value: a number from 0 to 1".into()))?;
    changing(ctx, args)?.change().strength_set(strength).await?;
    ctx.hub.tell("theme", "theme.apply", json!({}));
    Ok(json!({}))
}

async fn effects_changed(ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
    ctx.acting()?;
    let effects = Effects::from_args(args)?;
    effects.saved(&SettingsFiles::of(&ctx.opts.dir)).await?;
    Ok(json!({}))
}

async fn your_picture_removed(ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
    ctx.acting()?;
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .map(Path::new)
        .filter(|path| yours::is_kept_copy(path))
        .ok_or_else(|| CmdError::bad_request("path: one of your pictures".into()))?;
    yours::forgotten(&SettingsFiles::of(&ctx.opts.dir), path).await?;
    Ok(json!({}))
}

struct Favourite {
    scheme: String,
    url: String,
    on: bool,
}

fn favourite_of(args: &Value) -> Result<Favourite, CmdError> {
    let scheme = args
        .get("scheme")
        .and_then(Value::as_str)
        .filter(|scheme| schemes::is_scheme_id(scheme))
        .ok_or_else(|| CmdError::bad_request("scheme: a scheme id".into()))?;
    let url = args
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("https://"))
        .ok_or_else(|| {
            CmdError::bad_request(
                "url: an https address (a picture of your own can't be one)".into(),
            )
        })?;
    let on = args
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("on: true or false".into()))?;
    Ok(Favourite {
        scheme: scheme.to_string(),
        url: url.to_string(),
        on,
    })
}

async fn favourite_changed(ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
    ctx.acting()?;
    let favourite = favourite_of(args)?;
    let files = SettingsFiles::of(&ctx.opts.dir);
    setting::favourite_set(&files, &favourite.scheme, &favourite.url, favourite.on).await?;
    Ok(json!({}))
}

struct Changing<'ctx> {
    ctx: &'ctx Ctx,
    files: SettingsFiles,
    mode: Mode,
}

impl Changing<'_> {
    fn change(&self) -> Change<'_> {
        Change {
            ctx: self.ctx,
            source: None,
            files: &self.files,
            mode: self.mode,
        }
    }
}

fn changing<'ctx>(ctx: &'ctx Ctx, args: &Value) -> Result<Changing<'ctx>, CmdError> {
    let mode = match args.get("try") {
        None | Some(Value::Null | Value::Bool(false)) => Mode::Save,
        Some(Value::Bool(true)) => Mode::Try,
        Some(_) => return Err(CmdError::bad_request("try: true or false".into())),
    };
    Ok(Changing {
        ctx,
        files: SettingsFiles::of(&ctx.opts.dir),
        mode,
    })
}

struct SettingsWatch {
    inotify: Inotify,
    saved_folder: Option<i32>,
    core_folder: i32,
    saved_name: String,
}

impl SettingsWatch {
    fn added(ctx: &Ctx) -> std::io::Result<SettingsWatch> {
        let files = SettingsFiles::of(&ctx.opts.dir);
        let inotify = Inotify::new()?;
        let core_folder = inotify.add(&ctx.opts.dir, dir_changes())?;
        let saved_folder = files.saved.parent().and_then(|folder| {
            std::fs::create_dir_all(folder).ok()?;
            inotify.add(folder, dir_changes()).ok()
        });
        let saved_name = files
            .saved
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(SettingsWatch {
            inotify,
            saved_folder,
            core_folder,
            saved_name,
        })
    }

    fn see_change(&self, events: &[Event]) -> bool {
        events.iter().any(|event| {
            let name = event.name_text();
            (event.wd == self.core_folder && name == Some(TRIAL_FILE))
                || (Some(event.wd) == self.saved_folder && name == Some(self.saved_name.as_str()))
        })
    }
}
