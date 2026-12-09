use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use super::act::Act;
use super::row::Row;
use super::text;
use super::text::Letters;
use super::text::Text;
use super::text::Typos;
use crate::util::desktop::Entry;
use crate::util::shell_words::shell_argv;

const USED_WEIGHT: f64 = 12.0;
const USED_MAX: f64 = 25.0;
const WINDOW_WEIGHT: f64 = 0.92;
const ACTION_WEIGHT: f64 = 0.9;
const GLYPH_WINDOW: &str = "\u{f2d0}";
const USE_HALF_LIFE: Duration = Duration::from_hours(72);
const STAMPS_KEPT_PER_APP: usize = 20;
const SUGGESTION_CANDIDATES: usize = 8;
const SUGGESTIONS_SHOWN: usize = 5;
const FOCUS_HISTORY_UNKNOWN: i64 = 99;
const NAME_LENGTH_TIEBREAK: f64 = 100.0;

#[derive(Clone, Debug, Default)]
pub(super) struct Uses {
    stamps_by_key: Vec<(String, Vec<f64>)>,
}

impl Uses {
    #[must_use]
    pub(super) fn load(path: &Path) -> Uses {
        Uses {
            stamps_by_key: read_stamps(path).unwrap_or_default(),
        }
    }

    fn score(&self, key: &str, now: f64) -> f64 {
        self.stamps_by_key
            .iter()
            .find(|(k, _)| k == key)
            .map_or(0.0, |(_, stamps)| frecency(stamps, now))
    }

    fn most_used(&self, count: usize, now: f64) -> Vec<String> {
        let mut ranked: Vec<(f64, &str)> = self
            .stamps_by_key
            .iter()
            .map(|(key, stamps)| (frecency(stamps, now), key.as_str()))
            .collect();
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
        ranked
            .into_iter()
            .take(count)
            .map(|(_, key)| key.to_string())
            .collect()
    }
}

fn read_stamps(path: &Path) -> Option<Vec<(String, Vec<f64>)>> {
    let file: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let uses = file.get("uses")?.as_object()?;
    let mut stamps_by_key = Vec::new();
    for (key, list) in uses {
        let Some(list) = list.as_array() else {
            continue;
        };
        let stamps: Vec<f64> = list.iter().map(py_float).collect::<Option<_>>()?;
        let start = stamps.len().saturating_sub(STAMPS_KEPT_PER_APP);
        stamps_by_key.push((key.clone(), stamps[start..].to_vec()));
    }
    Some(stamps_by_key)
}

#[must_use]
pub(super) fn uses_file(state_home: &Path) -> PathBuf {
    state_home.join("mars/launcher.json")
}

pub(super) fn record_use(file: &Path, app_id: &str, now: f64) -> io::Result<()> {
    let mut stamps_by_key = read_stamps(file).unwrap_or_default();
    match stamps_by_key.iter_mut().find(|(key, _)| key == app_id) {
        Some((_, stamps)) => stamps.push(now),
        None => stamps_by_key.push((app_id.to_string(), vec![now])),
    }
    let uses: serde_json::Map<String, Value> = stamps_by_key
        .into_iter()
        .map(|(key, stamps)| {
            let start = stamps.len().saturating_sub(STAMPS_KEPT_PER_APP);
            (key, json!(stamps[start..]))
        })
        .collect();
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, json!({"uses": uses}).to_string())?;
    fs::rename(&tmp, file)
}

fn py_float(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn frecency(stamps: &[f64], now: f64) -> f64 {
    let half_life = USE_HALF_LIFE.as_secs_f64();
    stamps
        .iter()
        .map(|stamp| 0.5f64.powf((now - stamp) / half_life))
        .sum()
}

struct AppAction {
    id: String,
    label: String,
    label_text: Text,
    fields: Vec<(Text, f64)>,
}

struct App {
    entry: Entry,
    fields: Vec<(Text, f64)>,
    actions: Vec<AppAction>,
}

impl App {
    fn new(entry: Entry) -> App {
        let name = entry.name.clone();
        let fields = vec![
            (Text::new(&name), 1.0),
            (Text::new(&entry.generic_name), 0.85),
            (Text::new(&entry.keywords.join(" ")), 0.85),
            (
                Text::new(entry.executable.rsplit('/').next().unwrap_or("")),
                0.8,
            ),
            (Text::new(id_stem(&entry.id)), 0.75),
        ];
        let actions = entry
            .actions
            .iter()
            .map(|action| AppAction {
                id: action.id.clone(),
                label: action.label.clone(),
                label_text: Text::new(&action.label),
                fields: vec![(Text::new(&action.label), 1.0), (Text::new(&name), 0.9)],
            })
            .collect();
        App {
            entry,
            fields,
            actions,
        }
    }

    fn name_tiebreak(&self) -> f64 {
        let length = u32::try_from(self.entry.name.chars().count()).unwrap_or(u32::MAX);
        f64::from(length) / NAME_LENGTH_TIEBREAK
    }
}

fn id_stem(desktop_id: &str) -> &str {
    desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id)
}

#[must_use]
pub(super) fn windows_of(clients: &Value) -> Vec<Value> {
    let mut list: Vec<Value> = clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c.get("mapped").and_then(Value::as_bool).unwrap_or(true))
        .filter(|c| {
            c.get("title")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
        })
        .cloned()
        .collect();
    list.sort_by_key(|c| {
        c.get("focusHistoryID")
            .and_then(Value::as_i64)
            .unwrap_or(FOCUS_HISTORY_UNKNOWN)
    });
    list
}

struct Window {
    address: String,
    pid: Option<u32>,
    title: String,
    workspace: String,
    app: Option<usize>,
    name: String,
    fields: Vec<(Text, f64)>,
}

pub(super) struct Apps {
    installed: Vec<App>,
    by_id: HashMap<String, usize>,
    by_window_class: HashMap<String, usize>,
    windows: Vec<Window>,
    last_window_by_app_id: HashMap<String, usize>,
    uses: Uses,
}

impl Apps {
    #[must_use]
    pub(super) fn load(entries: Vec<Entry>, desktops: &[String], uses: Uses) -> Apps {
        let installed: Vec<App> = entries
            .into_iter()
            .filter(|e| e.should_show(desktops))
            .map(App::new)
            .collect();
        let by_id = installed
            .iter()
            .enumerate()
            .map(|(i, a)| (a.entry.id.clone(), i))
            .collect();
        Apps {
            by_window_class: by_window_class(&installed),
            installed,
            by_id,
            windows: vec![],
            last_window_by_app_id: HashMap::new(),
            uses,
        }
    }

    pub(super) fn set_windows(&mut self, clients: &[Value]) {
        self.windows = clients.iter().map(|c| self.window_of(c)).collect();
        self.last_window_by_app_id.clear();
        for (index, window) in self.windows.iter().enumerate() {
            if let Some(app) = window.app {
                self.last_window_by_app_id
                    .entry(self.installed[app].entry.id.clone())
                    .or_insert(index);
            }
        }
    }

    fn window_of(&self, client: &Value) -> Window {
        let field = |k: &str| {
            client
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let class = if field("class").is_empty() {
            field("initialClass")
        } else {
            field("class")
        };
        let app = self.by_window_class.get(&text::lower(&class)).copied();
        let name = app.map_or_else(|| field("class"), |i| self.installed[i].entry.name.clone());
        let title = field("title");
        let fields = vec![(Text::new(&name), 1.0), (Text::new(&title), 1.0)];
        let workspace = client
            .pointer("/workspace/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Window {
            address: field("address"),
            pid: client
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|pid| u32::try_from(pid).ok()),
            title,
            workspace,
            app,
            name,
            fields,
        }
    }

    #[must_use]
    pub(super) fn rows(&self, words: &[String], now: f64) -> Vec<Row> {
        if words.is_empty() {
            return self.suggestions(now);
        }
        let mut found = Vec::new();
        for app in &self.installed {
            if let Some(score) = text::best(words, &app.fields, Letters::MayScatter, Typos::Refused)
            {
                let score = score + self.used_bonus(&app.entry.id, now) - app.name_tiebreak();
                found.push(self.app_row(app, score, "Application"));
            }
            found.extend(
                app.actions
                    .iter()
                    .filter(|action| names_action(words, action))
                    .filter_map(|action| {
                        let score =
                            text::best(words, &action.fields, Letters::MayScatter, Typos::Refused)?;
                        Some(action_row(app, action, score * ACTION_WEIGHT))
                    }),
            );
        }
        for window in self.windows.iter().filter(|w| !self.stands_for_its_app(w)) {
            if let Some(score) =
                text::best(words, &window.fields, Letters::MayScatter, Typos::Refused)
            {
                found.push(self.window_row(window, score * WINDOW_WEIGHT));
            }
        }
        found
    }

    fn stands_for_its_app(&self, window: &Window) -> bool {
        window.app.is_some_and(|app| {
            text::lower(&window.title) == text::lower(&self.installed[app].entry.name)
                && self.windows.iter().filter(|w| w.app == Some(app)).count() == 1
        })
    }

    #[must_use]
    pub(super) fn knows(&self, desktop_id: &str) -> bool {
        self.by_id.contains_key(desktop_id)
    }

    #[must_use]
    pub(super) fn icon(&self, desktop_id: &str) -> Option<&str> {
        let &index = self.by_id.get(desktop_id)?;
        self.installed[index].entry.icon.as_deref()
    }

    #[must_use]
    pub(super) fn window_keys_titled(&self, pid: u32, title_start: &str) -> Vec<String> {
        self.windows
            .iter()
            .filter(|window| window.pid == Some(pid) && window.title.starts_with(title_start))
            .map(|window| format!("window:{}", window.address))
            .collect()
    }

    fn suggestions(&self, now: f64) -> Vec<Row> {
        self.uses
            .most_used(SUGGESTION_CANDIDATES, now)
            .into_iter()
            .filter_map(|key| {
                let &index = self.by_id.get(&key)?;
                let score = self.used_bonus(&key, now);
                Some(self.app_row(&self.installed[index], score, "Frequent"))
            })
            .take(SUGGESTIONS_SHOWN)
            .collect()
    }

    fn used_bonus(&self, id: &str, now: f64) -> f64 {
        let used = self.uses.score(id, now);
        if used == 0.0 {
            0.0
        } else {
            USED_MAX.min(USED_WEIGHT * (1.0 + used).log2())
        }
    }

    fn app_row(&self, app: &App, score: f64, kind: &str) -> Row {
        let window = self
            .last_window_by_app_id
            .get(&app.entry.id)
            .map(|&index| &self.windows[index]);
        let running = window.is_some();
        let mut row = Row::new(
            app.entry.name.clone(),
            if running { "Running" } else { kind },
            score,
            format!("app:{}", app.entry.id),
        );
        match &app.entry.glyph {
            Some(glyph) => row.glyph.clone_from(glyph),
            None => row.icon.clone_from(&app.entry.icon),
        }
        row.app_used = Some(app.entry.id.clone());
        if let Some(window) = window {
            row.running = true;
            row.alt = true;
            row.alt_hint = "new window".into();
            row.act = Some(Act::focus_window(&window.address));
            row.alt_act = Some(opening(&app.entry, None));
        } else {
            row.act = Some(opening(&app.entry, None));
        }
        row
    }

    fn window_row(&self, window: &Window, score: f64) -> Row {
        let mut row = Row::new(
            window.title.clone(),
            "Window",
            score,
            format!("window:{}", window.address),
        );
        row.icon = window
            .app
            .and_then(|i| self.installed[i].entry.icon.clone());
        row.glyph = GLYPH_WINDOW.into();
        row.sub = if window.workspace.is_empty() {
            window.name.clone()
        } else {
            format!("{} · workspace {}", window.name, window.workspace)
        };
        row.act = Some(Act::focus_window(&window.address));
        row
    }
}

fn by_window_class(installed: &[App]) -> HashMap<String, usize> {
    let mut by_class: HashMap<String, usize> = HashMap::new();
    for (index, app) in installed.iter().enumerate() {
        let stem = text::lower(id_stem(&app.entry.id));
        let last_part = stem.rsplit('.').next().unwrap_or("").to_string();
        by_class.entry(stem).or_insert(index);
        by_class.entry(last_part).or_insert(index);
        if let Some(wm_class) = &app.entry.wm_class {
            by_class.insert(text::lower(wm_class), index);
        }
    }
    by_class
}

fn names_action(words: &[String], action: &AppAction) -> bool {
    words.iter().any(|w| {
        text::text_score(w, &action.label_text, Letters::MayScatter, Typos::Refused).is_some()
    })
}

fn action_row(app: &App, action: &AppAction, score: f64) -> Row {
    let mut row = Row::new(
        action.label.clone(),
        &app.entry.name,
        score,
        format!("action:{}:{}", app.entry.id, action.id),
    );
    row.icon.clone_from(&app.entry.icon);
    row.app_used = Some(app.entry.id.clone());
    row.act = Some(opening(&app.entry, Some(&action.id)));
    row
}

fn terminal_argv(entry: &Entry) -> Option<Vec<String>> {
    let argv: Vec<String> = shell_argv(&entry.exec)?
        .into_iter()
        .filter(|word| !word.starts_with('%'))
        .collect();
    (!argv.is_empty()).then_some(argv)
}

fn opening(entry: &Entry, action: Option<&str>) -> Act {
    if entry.terminal
        && action.is_none()
        && let Some(argv) = terminal_argv(entry)
    {
        return Act::command("spawn.cmd", json!({"argv": argv, "terminal": true}));
    }
    match action {
        Some(action) => Act::command(
            "spawn.app",
            json!({"desktop_id": entry.id, "action": action}),
        ),
        None => Act::command("spawn.app", json!({"desktop_id": entry.id})),
    }
}

#[cfg(test)]
mod tests;
