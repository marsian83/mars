use std::path::PathBuf;

use super::autostart_file::{AutostartFile, EXEC, SKIP};
use crate::util::desktop;
use crate::util::shell_words::shell_argv;

const TYPE: &str = "Type";
const APPLICATION: &str = "Application";
const TRY_EXEC: &str = "TryExec";
const ONLY_SHOW_IN: &str = "OnlyShowIn";
const NOT_SHOW_IN: &str = "NotShowIn";
const PHASE: &str = "X-GNOME-Autostart-Phase";
const GNOME: &str = "GNOME";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    Runs,
    Hidden,
    NotInstalled,
    Never,
}

pub(super) struct Session<'session> {
    pub desktops: &'session [String],
    pub path: &'session [PathBuf],
}

#[must_use]
pub(super) fn would_start(file: &AutostartFile, session: &Session<'_>) -> Start {
    if file.hidden() {
        return Start::Hidden;
    }
    would_start_shown(file, session)
}

#[must_use]
pub(super) fn would_start_shown(file: &AutostartFile, session: &Session<'_>) -> Start {
    if file.unreadable || file.flag(SKIP) || file.field(TYPE) != Some(APPLICATION) {
        return Start::Never;
    }
    let Some(exec) = file.field(EXEC) else {
        return Start::Never;
    };
    if let Some(try_exec) = file.field(TRY_EXEC)
        && !desktop::installed(try_exec, session.path)
    {
        return Start::NotInstalled;
    }
    let Some(program) = shell_argv(exec).and_then(|words| words.into_iter().next()) else {
        return Start::Never;
    };
    if !desktop::installed(&program, session.path) {
        return Start::NotInstalled;
    }
    if shown_in(file, session.desktops) {
        Start::Runs
    } else {
        Start::Never
    }
}

fn shown_in(file: &AutostartFile, desktops: &[String]) -> bool {
    let mut only = desktop::semicolon_list(file.field(ONLY_SHOW_IN));
    let mut not = desktop::semicolon_list(file.field(NOT_SHOW_IN));
    if file.field(PHASE).is_some() {
        let only_named_some = !only.is_empty();
        only.retain(|named| named != GNOME);
        if only_named_some && only.is_empty() {
            return false;
        }
        not.push(GNOME.to_string());
    }
    for desktop in desktops {
        if only.contains(desktop) {
            return true;
        }
        if not.contains(desktop) {
            return false;
        }
    }
    only.is_empty()
}
