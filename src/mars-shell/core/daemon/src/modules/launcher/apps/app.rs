use std::collections::HashMap;

use serde_json::json;

use super::super::act::Act;
use super::super::row::Row;
use super::super::text;
use super::super::text::Letters;
use super::super::text::Text;
use super::super::text::Typos;
use crate::util::desktop::Entry;
use crate::util::shell_words::shell_argv;

const NAME_LENGTH_TIEBREAK: f64 = 100.0;

pub(super) struct AppAction {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) label_text: Text,
    pub(super) fields: Vec<(Text, f64)>,
}

pub(super) struct App {
    pub(super) entry: Entry,
    pub(super) fields: Vec<(Text, f64)>,
    pub(super) actions: Vec<AppAction>,
}

impl App {
    pub(super) fn new(entry: Entry) -> App {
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

    pub(super) fn name_tiebreak(&self) -> f64 {
        let length = u32::try_from(self.entry.name.chars().count()).unwrap_or(u32::MAX);
        f64::from(length) / NAME_LENGTH_TIEBREAK
    }
}

fn id_stem(desktop_id: &str) -> &str {
    desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id)
}

pub(super) fn by_window_class(installed: &[App]) -> HashMap<String, usize> {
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

pub(super) fn names_action(words: &[String], action: &AppAction) -> bool {
    words.iter().any(|w| {
        text::text_score(w, &action.label_text, Letters::MayScatter, Typos::Refused).is_some()
    })
}

pub(super) fn action_row(app: &App, action: &AppAction, score: f64) -> Row {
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

pub(super) fn opening(entry: &Entry, action: Option<&str>) -> Act {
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
