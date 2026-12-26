use std::env;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use tokio::task::{Id, JoinError, JoinSet};

use super::applying::{self, Applied, Targets};
use super::build_claim;
use super::choice::{self, PointerChoice, PointerSize};
use super::fetching::{Fetcher, Fetching};
use super::installed_folders;
use super::installing;
use super::local::{Archive, Collection};
use super::look::Look;
use super::pictures::{self, PictureAsk};
use super::places::Places;
use super::redrawing::Redraws;
use super::switching::{Asker, Prepared, Switches};
use super::trying::{self, TrialWhenAsked, TrialWrite};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{self, SettingsError};
use crate::modules::theme::trial::{SettingsFiles, TRIAL_FILE};
use crate::options::Profile;
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::inotify::{Event, Inotify, dir_changes};
use crate::util::xdg;

pub(super) const TOPIC: &str = "pointer";
pub(super) const CATALOG_FOLDER: &str = "pointers";
const CATALOG_SETTLE: Duration = Duration::from_millis(40);
const LOGIN_POINTER: &str = "XCURSOR_THEME";

#[derive(Default)]
struct Choices {
    saved: PointerChoice,
    in_effect: PointerChoice,
}

struct Staged {
    archive: Archive,
    cmd: Cmd,
    trial: TrialWhenAsked,
    over: PointerChoice,
}

pub(super) struct Runner {
    ctx: Ctx,
    files: SettingsFiles,
    places: Places,
    catalog_dir: Option<PathBuf>,
    collection: Collection,
    imports: JoinSet<Option<Staged>>,
    import_cancelled: bool,
    choices: Choices,
    settings_unreadable: bool,
    applied: Option<Applied>,
    previewed: bool,
    login_pointer: Option<String>,
    switches: Switches,
    redraws: Redraws,
    fetching: Fetching,
    fetcher: Fetcher,
    requests: JoinSet<()>,
    last_kept: Vec<String>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Runner> {
        let catalog_dir = schemes::source_dir().map(|theme| theme.join(CATALOG_FOLDER));
        let files = SettingsFiles::of(&ctx.opts.dir);
        let places = Places::of_this_core();
        let collection = Collection::read(catalog_dir.clone(), places.imports.clone()).await?;
        let (fetching, fetcher) = Fetching::started();
        let switches = Switches::new(places.clone(), fetcher.clone());
        let redraws = Redraws::new(places.clone(), fetcher.clone());
        let mut runner = Runner {
            applied: Applied::read(&places.state_file).await,
            previewed: false,
            ctx,
            files,
            places,
            catalog_dir,
            collection,
            imports: JoinSet::new(),
            import_cancelled: false,
            choices: Choices::default(),
            settings_unreadable: false,
            login_pointer: env::var(LOGIN_POINTER).ok().filter(|name| !name.is_empty()),
            switches,
            redraws,
            fetching,
            fetcher,
            requests: JoinSet::new(),
            last_kept: Vec::new(),
        };
        runner.choices_read().await;
        runner.publish();
        runner.leftovers_removed().await;
        runner.in_effect_applied().await;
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
        let trial_watch = inotify.add(&self.ctx.opts.dir, dir_changes())?;
        loop {
            tokio::select! {
                cmd = self.ctx.cmd() => self.command(cmd).await,
                Some(ask) = self.fetching.asks.recv() => self.fetching.ask(ask),
                Some(fetched) = self.fetching.running.join_next(), if !self.fetching.running.is_empty() => {
                    match fetched {
                        Ok(fetched) => self.fetching.finished(fetched),
                        Err(error) => log::warn!("a pointer download: {error}"),
                    }
                }
                Some(joined) = self.switches.tasks.join_next_with_id(), if !self.switches.tasks.is_empty() => {
                    self.prepared(joined).await;
                }
                Some(joined) = self.redraws.tasks.join_next_with_id(), if !self.redraws.tasks.is_empty() => {
                    self.redraws.done(joined);
                }
                Some(shown) = self.requests.join_next(), if !self.requests.is_empty() => {
                    if let Err(error) = shown {
                        log::warn!("a pointer request: {error}");
                    }
                }
                Some(import) = self.imports.join_next(), if !self.imports.is_empty() => {
                    match import {
                        Ok(Some(staged)) => self.imported(staged).await,
                        Ok(None) => {}
                        Err(error) => log::warn!("importing a pointer theme: {error}"),
                    }
                    self.publish();
                }
                changed = self.collection.watches.changed() => {
                    changed?;
                    tokio::time::sleep(CATALOG_SETTLE).await;
                    self.catalog_changed().await;
                }
                events = inotify.events() => {
                    let events = events?;
                    if catalog_watch.is_some_and(|watch| events.iter().any(|event| event.wd == watch)) {
                        tokio::time::sleep(CATALOG_SETTLE).await;
                        self.catalog_changed().await;
                    } else if names_trial(&events, trial_watch) {
                        self.reconcile().await;
                    }
                }
            }
        }
    }

    async fn command(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "pointer.cancel" if cmd.from.role.is_none() => {
                self.import_cancelled = true;
                if self
                    .switches
                    .current
                    .as_ref()
                    .is_some_and(|switch| matches!(switch.asker, Asker::Try { .. }))
                {
                    self.switches.replace_current();
                    self.refresh_imports().await;
                    self.publish();
                }
                cmd.reply.ok(json!({}));
            }
            "pointer.choose" => self.choose(cmd),
            "pointer.import" | "pointer.try" if !self.imports.is_empty() => {
                cmd.reply.err(CmdError::unavailable(
                    "A pointer theme is being imported.".into(),
                ));
            }
            "pointer.import" => self.import(cmd),
            "pointer.try" => self.tried(cmd).await,
            "pointer.preview" => self.previewed_size(cmd).await,
            "pointer.pictures" => self.show_pictures(cmd),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn choose(&mut self, cmd: Cmd) {
        if let Err(refusal) = self.ctx.acting() {
            return cmd.reply.err(refusal);
        }
        let hub = self.ctx.hub.clone();
        self.requests.spawn(async move {
            let downloads = xdg::user_dir_named("DOWNLOAD");
            let globs = [
                "*.zip", "*.tar", "*.tar.*", "*.tgz", "*.txz", "*.tbz2", "*.tzst",
            ];
            let ask = Ask {
                app: AskingApp::settings(),
                key: "pointer",
                title: "Install pointer theme",
                filter: Some(Filter::of_globs("Pointer themes", &globs)),
                multiple: false,
                folder: downloads.as_deref(),
            };
            let answer = file_chooser::files_chosen(&hub, &ask).await.map(|paths| {
                paths
                    .first()
                    .map_or_else(|| json!({}), |path| json!({"path": path}))
            });
            cmd.reply.send(answer);
        });
    }

    fn import(&mut self, cmd: Cmd) {
        if let Err(refusal) = self.ctx.acting() {
            return cmd.reply.err(refusal);
        }
        let Some(path) = cmd.args["path"]
            .as_str()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        else {
            return cmd.reply.err(CmdError::bad_request(
                "Choose a pointer theme archive.".into(),
            ));
        };
        let root = self.places.imports.clone();
        self.import_cancelled = false;
        let files = self.files.clone();
        let over = self.choices.in_effect.clone();
        self.imports.spawn(async move {
            let trial = trying::trial_when_asked(&files).await;
            match Archive::stage(&path, &root).await {
                Ok(archive) => Some(Staged {
                    archive,
                    cmd,
                    trial,
                    over,
                }),
                Err(error) => {
                    cmd.reply.err(error);
                    None
                }
            }
        });
        self.publish();
    }

    async fn imported(&mut self, staged: Staged) {
        let Staged {
            archive,
            cmd,
            trial,
            over,
        } = staged;
        if self.import_cancelled || self.choices.in_effect != over {
            archive.discard().await;
            return cmd.reply.ok(json!({}));
        }
        let theme = match self
            .collection
            .pending
            .offer(archive, &self.places.imports)
            .await
        {
            Ok(theme) => theme,
            Err(error) => return cmd.reply.err(error),
        };
        let choice = PointerChoice {
            theme: theme.id.clone(),
            colouring: choice::Colouring::Listed(theme.first_colour().id.clone()),
            size: over.size,
        };
        self.collection.catalog.include([theme]);
        let look = Look::exact(&self.collection.catalog, &choice)
            .expect("a new theme has its first colour");
        self.switch_to(
            look,
            Asker::Try {
                reply: cmd.reply,
                choice,
                over,
                trial,
            },
        )
        .await;
    }

    async fn tried(&mut self, cmd: Cmd) {
        if let Err(refusal) = self.ctx.acting() {
            return cmd.reply.err(refusal);
        }
        let over = self.choices.in_effect.clone();
        let base = self.shown_choice(&over);
        let look = base
            .tried(&cmd.args, &self.collection.catalog)
            .and_then(|choice| {
                Look::exact(&self.collection.catalog, &choice)
                    .ok_or_else(|| CmdError::not_found(format!("no pointer {}", choice.theme)))
            });
        match look {
            Ok(look) => {
                let trial = trying::trial_when_asked(&self.files).await;
                let asker = Asker::Try {
                    reply: cmd.reply,
                    choice: look.choice.clone(),
                    over,
                    trial,
                };
                self.switch_to(look, asker).await;
            }
            Err(error) => cmd.reply.err(error),
        }
    }

    async fn previewed_size(&mut self, cmd: Cmd) {
        if let Err(refusal) = self.ctx.acting() {
            return cmd.reply.err(refusal);
        }
        let size = match cmd.args.get("size").map(choice::size_asked) {
            Some(Ok(size)) => size,
            Some(Err(error)) => return cmd.reply.err(error),
            None => {
                return cmd
                    .reply
                    .err(CmdError::bad_request("size: a size in px".into()));
            }
        };
        let Some(applied) = &self.applied else {
            return cmd
                .reply
                .err(CmdError::unavailable("no pointer is shown yet".into()));
        };
        let previewed = Applied {
            name: applied.name.clone(),
            size,
        };
        match applying::shown_by_hyprland(&previewed).await {
            Ok(()) => {
                self.previewed = true;
                cmd.reply.ok(json!({}));
            }
            Err(error) => cmd.reply.err(error.into()),
        }
    }

    fn show_pictures(&mut self, cmd: Cmd) {
        let look = match pictures::look_asked(&cmd.args, &self.collection.catalog) {
            Ok(look) => look,
            Err(error) => return cmd.reply.err(error),
        };
        let ask = PictureAsk {
            look,
            places: self.places.clone(),
            fetcher: self.fetcher.clone(),
        };
        let reply = cmd.reply;
        self.requests.spawn(async move {
            reply.send(pictures::pictures(&ask).await);
        });
    }

    async fn catalog_changed(&mut self) {
        match Collection::read(self.catalog_dir.clone(), self.places.imports.clone()).await {
            Ok(collection) => self.collection = collection,
            Err(error) => return log::warn!("reading the pointer themes: {error}"),
        }
        self.reconcile().await;
    }

    async fn reconcile(&mut self) {
        self.choices_read().await;
        self.publish();
        self.in_effect_applied().await;
    }

    async fn choices_read(&mut self) {
        let files = self.files.clone();
        let read = tokio::task::spawn_blocking(move || choices_in(&files)).await;
        match read {
            Ok(Ok(choices)) => {
                self.choices = choices;
                self.settings_unreadable = false;
                self.settle_imports().await;
            }
            Ok(Err(error)) => {
                log::warn!("reading the pointer choice: {error}");
                self.settings_unreadable = true;
            }
            Err(error) => {
                log::warn!("reading the pointer choice: {error}");
                self.settings_unreadable = true;
            }
        }
    }

    async fn settle_imports(&mut self) {
        if self.settings_unreadable || self.ctx.acting().is_err() {
            return;
        }
        let preparing = self
            .switches
            .current
            .as_ref()
            .map_or("", |switch| switch.look.theme.id.as_str());
        self.collection
            .pending
            .settle(
                &mut self.collection.catalog,
                &self.places.imports,
                &self.choices.saved.theme,
                &[&self.choices.in_effect.theme, preparing],
            )
            .await;
    }

    async fn refresh_imports(&mut self) {
        if !self.collection.pending.is_empty() {
            self.choices_read().await;
        }
    }

    async fn in_effect_applied(&mut self) {
        if self.ctx.acting().is_err() || self.switches.is_trying_over(&self.choices.in_effect) {
            return;
        }
        let Some(look) = self.look_to_apply() else {
            return;
        };
        let wanted = applied_of(&look);
        if self.switches.is_heading_to(&wanted.name) {
            return;
        }
        if !self.previewed
            && self.applied.as_ref() == Some(&wanted)
            && self.is_installed(&wanted.name).await
        {
            self.switches.replace_current();
            self.redraws.follow(&look).await;
            self.publish();
            self.sweep().await;
            return;
        }
        self.switch_to(look, Asker::Reconcile).await;
    }

    fn look_to_apply(&self) -> Option<Look> {
        let chosen = &self.choices.in_effect;
        let readable = if self.settings_unreadable {
            None
        } else {
            Look::chosen(&self.collection.catalog, chosen)
        };
        match (readable, &self.applied) {
            (Some(look), _) => Some(look),
            (None, Some(applied)) => {
                log::warn!(
                    "the pointer {} can't be read now: keeping {}",
                    chosen.theme,
                    applied.name
                );
                None
            }
            (None, None) => Look::in_effect(&self.collection.catalog, chosen),
        }
    }

    async fn is_installed(&self, name: &str) -> bool {
        !self.switches.is_preparing(name)
            && installing::is_folder(&self.places.icons.join(name)).await
    }

    async fn switch_to(&mut self, look: Look, asker: Asker) {
        if self.is_installed(&look.install_name()).await {
            self.switches.replace_current();
            return self.finish(look, asker).await;
        }
        self.switches.begin(look, asker);
        self.publish();
    }

    async fn prepared(&mut self, joined: Result<(Id, Prepared), JoinError>) {
        let Some((switch, installed)) = self.switches.done(joined) else {
            return;
        };
        match installed {
            Ok(()) => self.finish(switch.look, switch.asker).await,
            Err(error) => {
                match switch.asker {
                    Asker::Try { reply, .. } => reply.err(error.into()),
                    Asker::Reconcile => log::warn!("pointer {}: {error}", switch.look.theme.name),
                }
                self.refresh_imports().await;
                self.publish();
            }
        }
    }

    async fn finish(&mut self, look: Look, asker: Asker) {
        let response = match asker {
            Asker::Try {
                reply,
                choice,
                trial,
                ..
            } => {
                let result = match self.tried_written(&choice, trial).await {
                    Ok(TrialWrite::Written) => self.applied_now(&look).await,
                    Ok(TrialWrite::TrialEnded) => Ok(()),
                    Err(error) => Err(error),
                };
                Some((reply, result))
            }
            Asker::Reconcile => {
                if let Err(error) = self.applied_now(&look).await {
                    log::warn!("pointer {}: {}", look.theme.name, error.msg);
                }
                None
            }
        };
        if self.applied == Some(applied_of(&look)) {
            self.redraws.follow(&look).await;
        }
        self.refresh_imports().await;
        self.publish();
        if let Some((reply, result)) = response {
            reply.send(result.map(|()| json!({})));
        }
        self.sweep().await;
    }

    async fn tried_written(
        &mut self,
        choice: &PointerChoice,
        trial: TrialWhenAsked,
    ) -> Result<TrialWrite, CmdError> {
        let files = self.files.clone();
        let entries = choice.entries();
        let written = tokio::task::spawn_blocking(move || {
            trying::written_if_still_trying(&files, &entries, trial)
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
        if written == TrialWrite::Written {
            self.choices.in_effect = choice.clone();
        }
        Ok(written)
    }

    async fn applied_now(&mut self, look: &Look) -> Result<(), CmdError> {
        let wanted = applied_of(look);
        applying::shown_by_hyprland(&wanted).await?;
        self.previewed = false;
        let targets = Targets {
            default_theme_file: &self.places.default_theme_file,
            state_file: &self.places.state_file,
        };
        let failures = applying::followers_told(&wanted, targets).await;
        self.applied = Some(wanted);
        if failures.is_empty() {
            return Ok(());
        }
        let said: Vec<String> = failures.iter().map(ToString::to_string).collect();
        Err(CmdError::new("failed", said.join("; ")))
    }

    fn kept_names(&self) -> Option<Vec<String>> {
        if self.settings_unreadable {
            return None;
        }
        let chosen: Vec<String> = [&self.choices.saved, &self.choices.in_effect]
            .into_iter()
            .map(|choice| {
                Look::chosen(&self.collection.catalog, choice).map(|look| look.install_name())
            })
            .collect::<Option<_>>()?;
        let mut kept: Vec<String> = chosen
            .into_iter()
            .chain(self.applied.as_ref().map(|applied| applied.name.clone()))
            .chain(self.login_pointer.clone())
            .chain(self.switches.names_in_the_making().cloned())
            .chain(self.redraws.names().cloned())
            .chain(build_claim::names_being_built())
            .collect();
        kept.sort();
        kept.dedup();
        Some(kept)
    }

    fn may_sweep(&self) -> bool {
        self.ctx.opts.profile == Profile::Live && self.ctx.acting().is_ok()
    }

    async fn sweep(&mut self) {
        if !self.may_sweep() {
            return;
        }
        let Some(kept) = self.kept_names() else {
            return;
        };
        if kept == self.last_kept {
            return;
        }
        let icons = self.places.icons.clone();
        let sweeping = kept.clone();
        let swept = tokio::task::spawn_blocking(move || {
            installed_folders::installed_swept(&icons, &sweeping)
        })
        .await;
        match swept {
            Ok(Ok(removed)) => {
                self.last_kept = kept;
                for folder in removed {
                    log::info!("removed the unused pointer {}", folder.display());
                }
            }
            Ok(Err(error)) => log::warn!("sweeping old pointers: {error}"),
            Err(error) => log::warn!("sweeping old pointers: {error}"),
        }
    }

    async fn leftovers_removed(&self) {
        if !self.may_sweep() {
            return;
        }
        Archive::clear_interrupted(&self.places.imports).await;
        let work = self.places.work.clone();
        let icons = self.places.icons.clone();
        let building = build_claim::names_being_built();
        let installed_kept = self.kept_names();
        let swept = tokio::task::spawn_blocking(move || {
            installed_folders::work_swept(&work, &building)?;
            installed_folders::unfinished_swept(&icons, &building)?;
            if let Some(kept) = installed_kept {
                installed_folders::installed_swept(&icons, &kept)?;
            }
            Ok::<(), io::Error>(())
        })
        .await;
        match swept {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::warn!("removing unfinished pointers: {error}"),
            Err(error) => log::warn!("removing unfinished pointers: {error}"),
        }
    }

    fn shown_choice(&self, choice: &PointerChoice) -> PointerChoice {
        let shown = if self.applied.is_some() {
            Look::chosen(&self.collection.catalog, choice)
        } else {
            Look::in_effect(&self.collection.catalog, choice)
        };
        shown.map_or_else(|| choice.clone(), |look| look.choice)
    }

    fn publish(&self) {
        let mut state = json!({
            "themes": self.collection.catalog.listing(),
            "in_effect": self.shown_choice(&self.choices.in_effect).as_json(),
            "saved": self.shown_choice(&self.choices.saved).as_json(),
            "sizes": PointerSize::limits_json(),
        });
        if let Some(switch) = &self.switches.current {
            state["busy"] = switch.look.busy_json();
        }
        if !self.imports.is_empty() {
            state["importing"] = json!(true);
        }
        self.ctx.state(TOPIC, state);
    }
}

fn choices_in(files: &SettingsFiles) -> Result<Choices, SettingsError> {
    let _trial_lock = settings_file::locked_folder(&files.trial)?;
    let saved = settings_file::read_settings(&files.saved)?.pointer;
    let in_effect = files.read_in_effect()?.pointer;
    Ok(Choices {
        saved: PointerChoice::from_setting(&saved),
        in_effect: PointerChoice::from_setting(&in_effect),
    })
}

fn applied_of(look: &Look) -> Applied {
    Applied {
        name: look.install_name(),
        size: look.size,
    }
}

fn names_trial(events: &[Event], trial_watch: i32) -> bool {
    events
        .iter()
        .any(|event| event.wd == trial_watch && event.name_text() == Some(TRIAL_FILE))
}
