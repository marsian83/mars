use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

use super::commands::list_failed;
use super::search_path::SearchPath;
use crate::mailbox::CmdError;
use crate::modules::spawn;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::desktop;
use crate::util::desktop::Entry;
use crate::util::kept_lines::KeptLines;

const LIST_NAME: &str = "xdg-terminals.list";
const CHOOSER: &str = "xdg-terminal-exec";
const PRINT_ID: &str = "--print-id";
const CATEGORY: &str = "TerminalEmulator";
const ACTION_MARK: char = ':';
const DATA_FOLDER: &str = "xdg-terminal-exec";

#[derive(Default)]
pub struct ChosenTerminal {
    last: Option<LastChoice>,
}

struct LastChoice {
    changed_at: Vec<Option<SystemTime>>,
    entry: Option<(String, Option<String>)>,
}

impl ChosenTerminal {
    #[must_use]
    pub(crate) fn entry(&mut self) -> Option<(String, Option<String>)> {
        let changed_at = choice_changed_at(&SearchPath::from_env());
        if let Some(last) = self
            .last
            .as_ref()
            .filter(|last| last.changed_at == changed_at)
        {
            return last.entry.clone();
        }
        let entry = chosen_entry();
        self.last = Some(LastChoice {
            changed_at,
            entry: entry.clone(),
        });
        entry
    }
}

fn choice_changed_at(search: &SearchPath) -> Vec<Option<SystemTime>> {
    let config_dirs = [&search.config_home].into_iter().chain(&search.config_dirs);
    let data_dirs = search.data_dirs.iter().map(|dir| dir.join(DATA_FOLDER));
    let lists_changed_at = config_dirs
        .cloned()
        .chain(data_dirs)
        .flat_map(|dir| search.lists_in(&dir, LIST_NAME))
        .map(|list| {
            fs::metadata(list)
                .and_then(|metadata| metadata.modified())
                .ok()
        });
    lists_changed_at
        .chain(desktop::application_folders_changed_at(&search.data_dirs))
        .collect()
}

#[must_use]
pub(super) fn is_terminal(entry: &Entry) -> bool {
    entry.categories.iter().any(|category| category == CATEGORY)
}

#[must_use]
pub(super) fn chosen_entry() -> Option<(String, Option<String>)> {
    let output = match Command::new(CHOOSER).arg(PRINT_ID).output() {
        Ok(output) => output,
        Err(error) => {
            log::warn!("{CHOOSER}: {error}");
            return None;
        }
    };
    if !output.status.success() {
        return None;
    }
    let printed = String::from_utf8(output.stdout).ok()?;
    let (id, action) = match printed.trim().split_once(ACTION_MARK) {
        Some((id, action)) => (
            id,
            Some(action.to_string()).filter(|action| !action.is_empty()),
        ),
        None => (printed.trim(), None),
    };
    (!id.is_empty()).then(|| (id.to_string(), action))
}

pub(super) fn choose(search: &SearchPath, entry: &Entry) -> Result<(), CmdError> {
    let line = match spawn::new_window_action(entry) {
        Some(action) => format!("{}{ACTION_MARK}{action}", entry.id),
        None => entry.id.clone(),
    };
    for path in lists_to_write(search) {
        let kept = KeptLines::read(&path)
            .map_err(|error| list_failed(&path, &error))?
            .unwrap_or_default();
        let mut text = format!("{line}\n").into_bytes();
        for kept_line in kept.lines().iter().filter(|old| !names(old, &entry.id)) {
            text.extend_from_slice(kept_line);
            text.push(b'\n');
        }
        write_atomically(&path, &text, Link::WriteTarget)
            .map_err(|error| list_failed(&path, &error))?;
    }
    Ok(())
}

fn names(line: &[u8], id: &str) -> bool {
    let Ok(line) = str::from_utf8(line).map(str::trim) else {
        return false;
    };
    line == id
        || line
            .strip_prefix(id)
            .is_some_and(|rest| rest.starts_with(ACTION_MARK))
}

fn lists_to_write(search: &SearchPath) -> Vec<PathBuf> {
    let shadowing = search.user_desktop_lists(LIST_NAME);
    [search.config_home.join(LIST_NAME)]
        .into_iter()
        .chain(shadowing.into_iter().filter(|path| path.exists()))
        .collect()
}
