use std::path::Path;

use serde_json::Value;
use serde_json::json;
use tokio::task;

use super::apps;
use super::live;
use super::page_search;
use super::places::Snapshot;
use super::projects;
use super::query::Index;
use super::settings;
use super::settings::Sources;
use super::settings_links;
use super::shortcuts;
use super::steam;
use super::things::Thing;
use super::timer_commands;
use super::timers;
use crate::module::Ctx;
use crate::modules::hypr;
use crate::util;
use crate::util::desktop;
use crate::util::machine_zone::machine_zone;
use crate::util::steam::installed;
use crate::util::xdg;

pub(super) struct Collected {
    pub(super) index: Index,
    pub(super) things_by_source: Vec<Vec<Thing>>,
    pub(super) timer_things: Vec<Thing>,
    pub(super) zen: Option<Snapshot>,
}

pub(super) fn all_things(things_by_source: &[Vec<Thing>], timer_things: &[Thing]) -> Vec<Thing> {
    things_by_source
        .iter()
        .flatten()
        .chain(timer_things)
        .cloned()
        .collect()
}

pub(super) fn thing_json(thing: &Thing) -> Value {
    json!({
        "title": thing.title,
        "kind": thing.kind,
        "sub": thing.sub,
        "glyph": thing.glyph,
        "key": thing.key,
        "verbs": thing.verbs,
        "stated": thing.stated,
        "weight": thing.weight,
        "level": thing.level,
        "takes_level": thing.takes_level,
        "confirm": thing.confirm,
        "act": thing.act.wire(),
    })
}

pub(super) async fn collect(ctx: &Ctx) -> Collected {
    let clients = hypr::socket::query("clients").await.unwrap_or(Value::Null);
    let binds = hypr::socket::query("binds").await.unwrap_or(Value::Null);
    let topics = live::Topics::from_hub(&ctx.hub);
    let zen_homes = page_search::zen_homes(ctx.opts.profile);
    let hub = ctx.hub.clone();
    let built = task::spawn_blocking(move || {
        let state = xdg::state();
        let now = util::now_s();
        let tz = machine_zone(&hub);
        let windows = apps::windows_of(&clients);
        let (apps, games) = load_apps_and_games(&state, &windows);
        let projects = load_projects(&windows);
        let pending = timers::load(&timer_commands::timers_file());
        let things_by_source: Vec<Vec<Thing>> = (0..settings::SOURCES)
            .map(|source| settings::source(source, &topics))
            .collect();
        let timer_things = timers::things(&pending, now, &tz);
        let things = all_things(&things_by_source, &timer_things);
        let index = Index {
            apps,
            games,
            projects,
            things,
            shortcuts: shortcuts::load(&binds),
            settings_links: settings_links::load(&hub),
            pending,
            phone: topics.phone(),
        };
        Collected {
            index,
            things_by_source,
            timer_things,
            zen: Snapshot::locate(&zen_homes, &page_search::copies_folder()),
        }
    });
    built
        .await
        .expect("reading the launcher's sources doesn't panic")
}

fn load_apps_and_games(state: &Path, windows: &[Value]) -> (apps::Apps, steam::Library) {
    let mut entries = desktop::all(
        &desktop::data_dirs(),
        &desktop::languages(),
        &desktop::path_dirs(),
    );
    let games = steam::Library::load(&installed::root(), &entries, windows);
    entries.retain(|entry| !games.replaces(entry));
    let mut apps = apps::Apps::load(
        entries,
        &desktop::current_desktops(),
        apps::Uses::load(&apps::uses_file(state)),
    );
    apps.set_windows(windows);
    (apps, games)
}

fn load_projects(windows: &[Value]) -> projects::Projects {
    let apps = desktop::installed_apps();
    let vscode = desktop::VSCODE_DESKTOP_IDS
        .iter()
        .find_map(|id| apps.app_for(id));
    let home = xdg::home().to_string_lossy().into_owned();
    let config = xdg::config();
    projects::Projects::load(
        &config.join("Code/User/workspaceStorage"),
        &home,
        windows,
        vscode.and_then(|app| app.icon),
    )
}
