use std::collections::HashMap;

use serde_json::Value;

use super::act::Act;
use super::row::Row;
use super::text;
use super::text::Letters;
use super::text::Text;
use super::text::Typos;
use crate::util::desktop::Entry;

mod app;
mod uses;
mod windows;

pub(super) use uses::Uses;
pub(super) use uses::record_use;
pub(super) use uses::uses_file;
pub(super) use windows::windows_of;

use app::App;
use app::action_row;
use app::by_window_class;
use app::names_action;
use app::opening;
use windows::Window;

const USED_WEIGHT: f64 = 12.0;
const USED_MAX: f64 = 25.0;
const WINDOW_WEIGHT: f64 = 0.92;
const ACTION_WEIGHT: f64 = 0.9;
const GLYPH_WINDOW: &str = "\u{f2d0}";
const SUGGESTION_CANDIDATES: usize = 8;
const SUGGESTIONS_SHOWN: usize = 5;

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

#[cfg(test)]
mod tests;
