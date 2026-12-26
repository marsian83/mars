mod applying;
mod choosing;
pub mod mars_theme;
mod profiles;
mod schedule;
mod trying;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::settings::SettingsWindow;
use crate::util::inotify::{Event, Inotify, dir_changes};
use applying::Applier;
use choosing::Setting;
pub use mars_core_theme_settings::modules::theme::{
    choice, colors, rendering, schemes, settings_file, trial,
};
use rendering::theme_dir;
use schemes::SCHEMES_TOPIC;
use trial::{Mode, SettingsFiles, TRIAL_FILE};

const COLORS_FILE: &str = "colors.css";
const SETTLE: Duration = Duration::from_millis(40);
const MISSING_RETRY: Duration = Duration::from_secs(30);
const APPLY_TIMEOUT: Duration = Duration::from_mins(3);

pub struct Theme;

impl Module for Theme {
    fn id(&self) -> &'static str {
        "theme"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("theme".into(), Kind::State),
            (SCHEMES_TOPIC.into(), Kind::State),
            (schedule::TOPIC.into(), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            "theme.profile_import" => return None,
            "theme.apply" | "theme.try" | "theme.set" | "theme.profile_try" => APPLY_TIMEOUT,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let source: Option<Arc<Path>> = schemes::source_dir().map(Arc::from);
            let colors_dir = theme_dir();
            let inotify = Inotify::new()?;
            let mut colors_watch = inotify.add(&colors_dir, dir_changes()).ok();
            let source_watches = SourceWatches::added(&inotify, source.as_deref());
            let mut tasks = JoinSet::new();
            let applier = Applier::started(&mut tasks, ctx.clone(), source.clone());
            let mut applying = applier.busy();
            let files = SettingsFiles::of(&ctx.opts.dir);
            let trial_watch = inotify.add(&ctx.opts.dir, dir_changes())?;
            let mut settings_window = SettingsWindow::followed(&ctx.hub);
            let parts = SettingParts::new(&ctx, source.as_deref(), &files, &applier);
            let mut shown = parts.initial(&mut tasks).await;
            loop {
                tokio::select! {
                    wake = shown.clock.wake() => {
                        wake?;
                        parts.setting(&mut shown, &mut tasks).switch_if_due().await;
                    }
                    events = inotify.events() => {
                        let events = events?;
                        let colors_changed = colors_watch.is_some_and(|watch| touches(&events, watch, COLORS_FILE));
                        let schemes_changed = source_watches.see_change(&events);
                        if colors_changed || schemes_changed {
                            tokio::time::sleep(SETTLE).await;
                        }
                        if colors_changed && !*applying.borrow() {
                            shown.reread(&ctx, source.as_deref(), &files).await;
                            ctx.hub.tell("portal", "portal.pulse", json!({}));
                        }
                        if schemes_changed {
                            publish_schemes(&ctx, source.as_deref()).await;
                            if shown.clock.enabled() {
                                parts.setting(&mut shown, &mut tasks).switch_if_due().await;
                            }
                        }
                        if touches(&events, trial_watch, TRIAL_FILE) {
                            parts.setting(&mut shown, &mut tasks).shown_now().await;
                        }
                    }
                    Some(Err(error)) = tasks.join_next() => log::warn!("a theme task: {error}"),
                    changed = applying.changed() => {
                        changed?;
                        if !*applying.borrow_and_update() {
                            shown.reread(&ctx, source.as_deref(), &files).await;
                        }
                    }
                    () = tokio::time::sleep(MISSING_RETRY), if colors_watch.is_none() => {
                        colors_watch = inotify.add(&colors_dir, dir_changes()).ok();
                        if colors_watch.is_some() {
                            shown.reread(&ctx, source.as_deref(), &files).await;
                        }
                    }
                    next = Request::next(&ctx, &mut settings_window) => next.handle(parts.setting(&mut shown, &mut tasks)).await,
                }
            }
        })
    }
}

enum Request {
    Cleanup,
    Command(Cmd),
}

impl Request {
    async fn next(ctx: &Ctx, window: &mut SettingsWindow) -> Self {
        tokio::select! {
            biased;
            () = window.left_over() => Self::Cleanup,
            cmd = ctx.cmd() => Self::Command(cmd),
        }
    }

    async fn handle(self, mut setting: Setting<'_>) {
        match self {
            Self::Cleanup => setting.drop_left_over_trial().await,
            Self::Command(cmd) => handle_command(setting, cmd).await,
        }
    }
}

struct SettingParts<'run> {
    ctx: &'run Ctx,
    source: Option<&'run Path>,
    files: &'run SettingsFiles,
    applier: &'run Applier,
}

impl<'run> SettingParts<'run> {
    fn new(
        ctx: &'run Ctx,
        source: Option<&'run Path>,
        files: &'run SettingsFiles,
        applier: &'run Applier,
    ) -> SettingParts<'run> {
        SettingParts {
            ctx,
            source,
            files,
            applier,
        }
    }

    async fn initial(&self, tasks: &mut JoinSet<()>) -> Shown {
        let mut shown = Shown::default();
        shown.reread(self.ctx, self.source, self.files).await;
        publish_schemes(self.ctx, self.source).await;
        self.setting(&mut shown, tasks).switch_if_due().await;
        shown
    }

    fn setting<'call>(
        &'call self,
        shown: &'call mut Shown,
        tasks: &'call mut JoinSet<()>,
    ) -> Setting<'call> {
        Setting {
            ctx: self.ctx,
            source: self.source,
            files: self.files,
            applier: self.applier,
            shown,
            tasks,
        }
    }
}

async fn handle_command(setting: Setting<'_>, cmd: Cmd) {
    match cmd.verb.as_str() {
        "theme.set" => setting.set(cmd, Mode::Save).await,
        "theme.try" => setting.set(cmd, Mode::Try).await,
        "theme.profiles"
        | "theme.profile_save"
        | "theme.profile_try"
        | "theme.profile_export"
        | "theme.profile_delete"
        | "theme.profile_import" => setting.profile(cmd).await,
        schedule::TOPIC => setting.change_schedule(cmd).await,
        "settings.save" => setting.save(cmd).await,
        "settings.revert" => setting.revert(cmd).await,
        "theme.apply" if cmd.from.role.is_none() => setting.applier.request(Some(cmd.reply)),
        "theme.apply" => cmd.reply.err(CmdError::denied(
            "theme.apply is core's own (the wallpaper asks it)".into(),
        )),
        verb => {
            let error = CmdError::unknown(format!("no command {verb}"));
            cmd.reply.err(error);
        }
    }
}

#[derive(Default)]
pub struct Shown {
    without_mtime: Option<Value>,
    clock: schedule::Clock,
}

impl Shown {
    fn publish(&mut self, ctx: &Ctx, state: Value) {
        let mut without_mtime = state.clone();
        if let Some(fields) = without_mtime.as_object_mut() {
            fields.remove("mtime");
        }
        if self.without_mtime.as_ref() == Some(&without_mtime) {
            return;
        }
        self.without_mtime = Some(without_mtime);
        ctx.state("theme", state);
    }

    async fn reread(&mut self, ctx: &Ctx, source: Option<&Path>, files: &SettingsFiles) {
        let source = source.map(Path::to_path_buf);
        let files = files.clone();
        let read = tokio::task::spawn_blocking(move || {
            let file = theme_dir().join(COLORS_FILE);
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let mut state = colors::colors_state(&text, colors::file_mtime(&file));
            let settings = files.in_effect_or_default();
            choosing::choice_shown(&mut state, source.as_deref(), &settings.theme);
            choosing::trial_shown(&mut state, source.as_deref(), &files);
            state
        })
        .await;
        match read {
            Ok(state) => self.publish(ctx, state),
            Err(error) => log::warn!("reading the theme: {error}"),
        }
    }
}

struct SourceWatches {
    source: Option<i32>,
    schemes: Option<i32>,
}

impl SourceWatches {
    fn added(inotify: &Inotify, source: Option<&Path>) -> SourceWatches {
        let Some(source) = source else {
            log::warn!("no theme folder in {}", mars_prefix::share().display());
            return SourceWatches {
                source: None,
                schemes: None,
            };
        };
        let watch = |folder: &Path| {
            inotify
                .add(folder, dir_changes())
                .inspect_err(|error| log::warn!("{}: {error}", folder.display()))
                .ok()
        };
        SourceWatches {
            source: watch(source),
            schemes: watch(&schemes::schemes_dir(source)),
        }
    }

    fn see_change(&self, events: &[Event]) -> bool {
        let in_schemes = self
            .schemes
            .is_some_and(|watch| events.iter().any(|event| event.wd == watch));
        let base = self
            .source
            .is_some_and(|watch| touches(events, watch, schemes::BASE_FILE));
        in_schemes || base
    }
}

fn touches(events: &[Event], watch: i32, name: &str) -> bool {
    events
        .iter()
        .any(|event| event.wd == watch && event.name_text() == Some(name))
}

async fn publish_schemes(ctx: &Ctx, source: Option<&Path>) {
    let Some(source) = source.map(Path::to_path_buf) else {
        ctx.state(SCHEMES_TOPIC, json!({"schemes": [], "recolour": []}));
        return;
    };
    match tokio::task::spawn_blocking(move || schemes::listing(&source)).await {
        Ok(listing) => ctx.state(SCHEMES_TOPIC, listing),
        Err(error) => log::warn!("listing the schemes: {error}"),
    }
}
