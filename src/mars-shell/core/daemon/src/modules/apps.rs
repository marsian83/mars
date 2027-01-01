use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::pin;
use std::sync::Arc;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinError;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::reduced_transparency;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{
    APPS, BROWSER, BROWSER_FEATURES, BROWSER_SITES, Entry, FOLLOW_THEME, ICON_COLOR, IconColor,
    SCROLL_TO_TOP, SITES, Settings, SettingsError, TRANSLUCENT, TopButton,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util;
use crate::util::desktop::INSTALLED_APPS_TOPIC;
use crate::util::inotify::{Inotify, dir_changes};

mod installed;
mod tinted_icons;
mod web_app;

const TOPIC: &str = "apps";
const ZEN_PROGRAM: &str = "zen-browser";
const BROWSER_PROGRAMS: [&str; 6] = [
    ZEN_PROGRAM,
    "firefox",
    "firefox-developer-edition",
    "librewolf",
    "floorp",
    "waterfox",
];
const BROWSER_SWITCHES: [&str; 3] = [FOLLOW_THEME, TRANSLUCENT, SITES];
const SITE: &str = "site";
const FEATURE: &str = "feature";
const FEATURES_BROWSER: &str = "zen-browser";
const BROWSER_FEATURE_IDS: [&str; 10] = [
    "picture_in_picture",
    "automatic_picture_in_picture",
    "pull_to_reload",
    "send_to_device",
    "finished_downloads",
    "floating_pop_ups",
    "sign_in_codes",
    "copy_image_text",
    "web_apps",
    "whole_page",
];
const SITES_FOLDER: &str = "browser-sites";
const SITE_EXTENSION: &str = "css";

pub struct Apps;

impl Module for Apps {
    fn id(&self) -> &'static str {
        "apps"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (INSTALLED_APPS_TOPIC.into(), Kind::List),
        ]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (tinted, icons_wanted) = watch::channel(false);
            let (icons_shown, mut icons_file) = watch::channel(None);
            let look = AppsLook {
                files: SettingsFiles::of(&ctx.opts.dir),
                sites_folder: schemes::source_dir()
                    .map(|theme| Arc::from(theme.join(SITES_FOLDER))),
                tinted,
                icons_file: icons_file.clone(),
            };
            let inotify = Inotify::new()?;
            if let Some(folder) = &look.sites_folder
                && let Err(error) = inotify.add(folder, dir_changes())
            {
                log::warn!("{}: {error}", folder.display());
            }
            look.publish(&ctx).await?;
            let mut icons = pin::pin!(tinted_icons::kept_fresh(icons_wanted, icons_shown));
            let mut listing = pin::pin!(installed::kept_listed(&ctx));
            loop {
                tokio::select! {
                    never = &mut icons => match never {},
                    ended = &mut listing => match ended? {},
                    Ok(()) = icons_file.changed() => look.publish(&ctx).await?,
                    events = inotify.events() => {
                        events?;
                        look.publish(&ctx).await?;
                    }
                    cmd = ctx.cmd() => match cmd.verb.as_str() {
                        "apps.browser" => look.set_browser(&ctx, cmd).await,
                        reduced_transparency::TOLD_TO_APPS if cmd.from.role.is_none() => {
                            look.follow_transparency(&ctx).await?;
                            cmd.reply.send(Ok(json!({})));
                        }
                        "apps.scroll_to_top" => look.set(&ctx, cmd, scroll_to_top_change).await,
                        "apps.theme_apps" => look.set(&ctx, cmd, theme_apps_change).await,
                        "apps.remove_web_app" => web_app::remove(&ctx, cmd).await,
                        "apps.icon_color" => look.set_icon_color(&ctx, cmd).await,
                        verb => cmd
                            .reply
                            .err(CmdError::unknown(format!("no command {verb}"))),
                    }
                }
            }
        })
    }
}

struct AppsLook {
    files: SettingsFiles,
    sites_folder: Option<Arc<Path>>,
    tinted: watch::Sender<bool>,
    icons_file: watch::Receiver<Option<PathBuf>>,
}

struct LookInEffect {
    state: Value,
    icon_color: IconColor,
}

impl AppsLook {
    async fn publish(&self, ctx: &Ctx) -> Result<(), JoinError> {
        let files = self.files.clone();
        let sites_folder = self.sites_folder.clone();
        let look = tokio::task::spawn_blocking(move || {
            LookInEffect::of(
                &files.in_effect_or_default(),
                &site_names(sites_folder.as_deref()),
            )
        })
        .await?;
        self.show(ctx, look);
        Ok(())
    }

    async fn set(
        &self,
        ctx: &Ctx,
        cmd: Cmd,
        change_in: fn(&Value) -> Result<LookChange, CmdError>,
    ) {
        let written = self.written(ctx, change_in(&cmd.args)).await;
        if written.is_ok() {
            ctx.hub.tell("theme", "theme.apply", json!({}));
        }
        cmd.reply.send(written.map(|()| json!({})));
    }

    async fn set_browser(&self, ctx: &Ctx, cmd: Cmd) {
        let wants_translucent = cmd.args.get(TRANSLUCENT) == Some(&Value::Bool(true));
        let let_through = match self.written(ctx, browser_change(&cmd.args)).await {
            Ok(()) if wants_translucent => self.let_through_again(ctx).await,
            written => written.map(|()| false),
        };
        if matches!(let_through, Ok(false)) {
            ctx.hub.tell("theme", "theme.apply", json!({}));
        }
        cmd.reply.send(let_through.map(|_| json!({})));
    }

    async fn let_through_again(&self, ctx: &Ctx) -> Result<bool, CmdError> {
        let internal = |error: JoinError| CmdError::new("internal", error.to_string());
        let files = self.files.clone();
        let accessibility =
            tokio::task::spawn_blocking(move || files.in_effect_or_default().accessibility)
                .await
                .map_err(internal)?;
        if accessibility.reduce_transparency {
            reduced_transparency::given_up(ctx).await?;
            self.publish(ctx).await.map_err(internal)?;
        }
        Ok(accessibility.reduce_transparency)
    }

    async fn follow_transparency(&self, ctx: &Ctx) -> Result<(), JoinError> {
        self.publish(ctx).await?;
        let files = self.files.clone();
        let browser =
            tokio::task::spawn_blocking(move || files.in_effect_or_default().browser).await?;
        if browser.follow_theme && browser.translucent {
            ctx.hub.tell("theme", "theme.apply", json!({}));
        }
        Ok(())
    }

    async fn set_icon_color(&self, ctx: &Ctx, cmd: Cmd) {
        let written = self.written(ctx, icon_color_change(&cmd.args)).await;
        cmd.reply.send(written.map(|()| json!({})));
    }

    async fn written(
        &self,
        ctx: &Ctx,
        change: Result<LookChange, CmdError>,
    ) -> Result<(), CmdError> {
        ctx.acting()?;
        let change = change?;
        let files = self.files.clone();
        let sites_folder = self.sites_folder.clone();
        let look = tokio::task::spawn_blocking(move || {
            let names = site_names(sites_folder.as_deref());
            let settings = change.written_to(&files, &names)?;
            Ok::<_, CmdError>(LookInEffect::of(&settings, &names))
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))??;
        self.show(ctx, look);
        Ok(())
    }

    fn show(&self, ctx: &Ctx, look: LookInEffect) {
        self.tinted.send_if_modified(|tinted| {
            let before = *tinted;
            *tinted = look.icon_color == IconColor::Tinted;
            *tinted != before
        });
        let mut state = look.state;
        state["tinted_icons"] = json!(self.icons_file.borrow().as_deref().unwrap_or(Path::new("")));
        ctx.state(TOPIC, state);
    }
}

impl LookInEffect {
    fn of(settings: &Settings, site_names: &[String]) -> LookInEffect {
        LookInEffect {
            state: apps_state(settings, site_names),
            icon_color: settings.apps.icon_color,
        }
    }
}

#[must_use]
fn site_id(name: &str) -> String {
    name.to_lowercase()
}

fn site_names(folder: Option<&Path>) -> Vec<String> {
    let Some(folder) = folder else {
        return Vec::new();
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            log::warn!("{}: {error}", folder.display());
            return Vec::new();
        }
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| site_name(&entry.ok()?.path()))
        .collect();
    names.sort();
    names
}

fn site_name(file: &Path) -> Option<String> {
    let name = file.file_stem()?.to_str()?;
    let is_site = file.extension()? == SITE_EXTENSION && !name.starts_with('.');
    is_site.then(|| name.to_string())
}

fn themed_browser(program: &str) -> Option<&'static str> {
    BROWSER_PROGRAMS.into_iter().find(|known| *known == program)
}

fn apps_state(settings: &Settings, site_names: &[String]) -> Value {
    let browser = &settings.browser;
    let follows = browser.follow_theme;
    let sites: Vec<Value> = site_names
        .iter()
        .map(|name| {
            let id = site_id(name);
            json!({"id": id, "name": name, "on": browser.site_on(&id)})
        })
        .collect();
    let features: Vec<Value> = BROWSER_FEATURE_IDS
        .iter()
        .map(|id| json!({"id": id, "on": browser.feature_on(id)}))
        .collect();
    json!({
        "theme_apps": settings.apps.follow_theme,
        "icon_color": settings.apps.icon_color.name(),
        "browser": {
            "installed": BROWSER_PROGRAMS.iter().any(|program| util::which(program).is_some()),
            "zen_installed": util::which(ZEN_PROGRAM).is_some(),
            "follow_theme": follows,
            "translucent": settings.browser_is_translucent(),
            "sites": {"on": follows && browser.sites, "list": sites},
            "features": {
                "able": util::which(FEATURES_BROWSER).is_some(),
                "list": features,
                "scroll_to_top": browser.scroll_to_top.name(),
            },
        }
    })
}

struct LookChange {
    table_name: &'static str,
    switches: Vec<(&'static str, Entry)>,
    site: Option<(String, bool)>,
    feature: Option<(String, bool)>,
}

impl LookChange {
    fn written_to(
        &self,
        files: &SettingsFiles,
        site_names: &[String],
    ) -> Result<Settings, CmdError> {
        let failed = |error: SettingsError| CmdError::new("failed", error.to_string());
        if let Some((id, _)) = &self.site
            && !site_names.iter().any(|name| site_id(name) == *id)
        {
            return Err(CmdError::not_found(format!("no site {id}")));
        }
        if let Some((id, _)) = &self.feature
            && !BROWSER_FEATURE_IDS.contains(&id.as_str())
        {
            return Err(CmdError::not_found(format!("no feature {id}")));
        }
        if !self.switches.is_empty() {
            files
                .written(Mode::Save, self.table_name, &self.switches)
                .map_err(failed)?;
        }
        for (table_name, choice) in [
            (BROWSER_SITES, &self.site),
            (BROWSER_FEATURES, &self.feature),
        ] {
            if let Some((id, on)) = choice {
                files
                    .written(Mode::Save, table_name, &[(id.as_str(), Entry::Flag(*on))])
                    .map_err(failed)?;
            }
        }
        files.read_in_effect().map_err(failed)
    }
}

fn browser_change(args: &Value) -> Result<LookChange, CmdError> {
    let mut switches = Vec::new();
    for key in BROWSER_SWITCHES {
        match args.get(key) {
            None => {}
            Some(Value::Bool(on)) => switches.push((key, Entry::Flag(*on))),
            Some(_) => return Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }
    let site = choice_in(args, SITE)?;
    let feature = choice_in(args, FEATURE)?;
    if switches.is_empty() && site.is_none() && feature.is_none() {
        return Err(CmdError::bad_request(
            "follow_theme, translucent or sites: true or false, or site or feature: {id, on}"
                .into(),
        ));
    }
    Ok(LookChange {
        table_name: BROWSER,
        switches,
        site,
        feature,
    })
}

fn theme_apps_change(args: &Value) -> Result<LookChange, CmdError> {
    match args.get("on") {
        Some(Value::Bool(on)) => Ok(LookChange {
            table_name: APPS,
            switches: vec![(FOLLOW_THEME, Entry::Flag(*on))],
            site: None,
            feature: None,
        }),
        _ => Err(CmdError::bad_request("on: true or false".into())),
    }
}

fn scroll_to_top_change(args: &Value) -> Result<LookChange, CmdError> {
    let place = args
        .get("place")
        .and_then(Value::as_str)
        .and_then(TopButton::from_name)
        .ok_or_else(|| {
            CmdError::bad_request("place: bottom_right, bottom_center, top_center or none".into())
        })?;
    let entry = match place {
        TopButton::BottomRight => Entry::Absent,
        TopButton::Nowhere => Entry::Flag(false),
        TopButton::BottomCenter | TopButton::TopCenter => Entry::Text(place.name().into()),
    };
    Ok(LookChange {
        table_name: BROWSER_FEATURES,
        switches: vec![(SCROLL_TO_TOP, entry)],
        site: None,
        feature: None,
    })
}

fn icon_color_change(args: &Value) -> Result<LookChange, CmdError> {
    let color = args
        .get("color")
        .and_then(Value::as_str)
        .and_then(IconColor::from_name)
        .ok_or_else(|| CmdError::bad_request("color: original or tinted".into()))?;
    let entry = match color {
        IconColor::Original => Entry::Absent,
        IconColor::Tinted => Entry::Text(color.name().into()),
    };
    Ok(LookChange {
        table_name: APPS,
        switches: vec![(ICON_COLOR, entry)],
        site: None,
        feature: None,
    })
}

fn choice_in(args: &Value, key: &str) -> Result<Option<(String, bool)>, CmdError> {
    let Some(choice) = args.get(key) else {
        return Ok(None);
    };
    let id = choice.get("id").and_then(Value::as_str);
    let on = choice.get("on").and_then(Value::as_bool);
    match (id, on) {
        (Some(id), Some(on)) => Ok(Some((id.to_string(), on))),
        _ => Err(CmdError::bad_request(format!(
            "{key}: {{id, on: true or false}}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_a_css_file_named_as_shown() {
        assert_eq!(
            site_name(Path::new("/t/browser-sites/YouTube.css")).as_deref(),
            Some("YouTube")
        );
        for not_a_site in [
            "/t/browser-sites/youtube-slots",
            "/t/browser-sites/.Hidden.css",
            "/t/LICENSE.catppuccin",
        ] {
            assert_eq!(site_name(Path::new(not_a_site)), None, "{not_a_site}");
        }
        assert_eq!(site_id("YouTube"), "youtube");
    }
}
