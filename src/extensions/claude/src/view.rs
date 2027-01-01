use std::fmt::Write;

use mars_ext::util::py;
use serde_json::Value;
use serde_json::json;

use super::session::Session;
use super::session::Status;
use super::text::Elapsed;
use super::text::first_line;
use super::text::state_text;

const GLYPH_PERMISSION: &str = "\u{f0bc4}";
const GLYPH_QUESTION: &str = "\u{f1738}";
const GLYPH_FINISHED: &str = "\u{f012c}";
const PROMPT_TOOLTIP_CHARS: usize = 280;
const TOOLTIP_SESSIONS: usize = 6;
const TOOLTIP_TITLE_CHARS: usize = 40;
const TERMINAL_ICON: &str = "utilities-terminal";

pub(super) struct Shown<'session> {
    pub session: &'session Session,
    pub title: String,
    pub prompt: String,
    pub doing: String,
}

impl Shown<'_> {
    fn doing_now(&self) -> &str {
        if self.session.status == Status::Idle {
            ""
        } else {
            &self.doing
        }
    }
}

struct Badge {
    glyph: &'static str,
    tip: &'static str,
}

fn badge(session: &Session) -> Option<Badge> {
    match (session.status, session.unseen) {
        (Status::Waiting, _) if session.wants_permission() => Some(Badge {
            glyph: GLYPH_PERMISSION,
            tip: "Wants permission",
        }),
        (Status::Waiting, _) => Some(Badge {
            glyph: GLYPH_QUESTION,
            tip: "Has a question",
        }),
        (_, true) => Some(Badge {
            glyph: GLYPH_FINISHED,
            tip: "Finished · right-click to mark it seen",
        }),
        _ => None,
    }
}

fn all_in_one_folder(list: &[Shown]) -> bool {
    list.len() > 1 && list.iter().all(|x| x.session.cwd == list[0].session.cwd)
}

fn row(shown: &Shown, now: f64, folder_in_header: bool, vscode_icons: &[String]) -> Value {
    let session = shown.session;
    let project = session.project();
    let state = state_text(session, now, shown.doing_now(), Elapsed::Shown);
    let short_state = state_text(session, now, &shown.doing, Elapsed::Hidden);
    let title_is_folder = shown.title == project;
    let beside_project = |state: &str| format!("{project} · {state}");
    let sub = if folder_in_header || title_is_folder {
        py::upper_first(&state)
    } else {
        beside_project(&state)
    };
    let short = if title_is_folder {
        py::upper_first(&short_state)
    } else {
        beside_project(&short_state)
    };
    let badge = badge(session);
    let icons: Vec<String> = if session.in_vscode() {
        vscode_icons.to_vec()
    } else {
        vec![TERMINAL_ICON.into()]
    };
    let id = if session.id.is_empty() {
        format!("pid:{}", session.pid)
    } else {
        session.id.clone()
    };
    json!({
        "id": id,
        "pid": session.pid,
        "title": shown.title,
        "project": project,
        "folder": session.cwd,
        "status": session.status.name(),
        "permission": session.wants_permission(),
        "vscode": session.in_vscode(),
        "from_afar": session.started_from_afar(),
        "unseen": session.unseen,
        "needs_you": session.needs_you(),
        "working": session.status == Status::Busy && !session.unseen,
        "sub": sub,
        "short": short,
        "prompt": tooltip_prompt(&shown.prompt),
        "badge": badge.as_ref().map(|b| b.glyph),
        "badge_tip": badge.as_ref().map(|b| b.tip),
        "icons": icons,
    })
}

#[must_use]
pub(super) fn rows(list: &[Shown], now: f64, vscode_icons: &[String]) -> Vec<Value> {
    let folder_in_header = all_in_one_folder(list);
    list.iter()
        .map(|shown| row(shown, now, folder_in_header, vscode_icons))
        .collect()
}

fn tooltip_prompt(prompt: &str) -> Option<String> {
    let words = py::split(prompt).join(" ");
    if words.is_empty() {
        return None;
    }
    let cut = if words.chars().count() > PROMPT_TOOLTIP_CHARS {
        let kept: String = words.chars().take(PROMPT_TOOLTIP_CHARS - 1).collect();
        format!("{}…", kept.trim_end_matches(py::space))
    } else {
        words
    };
    Some(format!("You: “{cut}”"))
}

fn plural(count: usize, ending: &'static str) -> &'static str {
    if count == 1 { "" } else { ending }
}

#[must_use]
pub(super) fn summary(list: &[Shown], now: f64, needed_you: u64, questions: u64) -> Value {
    let count = list.len();
    let needing = list.iter().filter(|x| x.session.needs_you()).count();
    let busy = list
        .iter()
        .filter(|x| x.session.status == Status::Busy)
        .count();
    let mut head = if count > 0 {
        format!("{count} session{}", plural(count, "s"))
    } else {
        "Claude Code".into()
    };
    if all_in_one_folder(list) {
        write!(head, " in {}", list[0].session.project()).expect("writing to a String");
    }
    let mut parts = vec![head];
    if needing > 0 {
        let verb_ending = if needing == 1 { "s" } else { "" };
        parts.push(format!("{needing} need{verb_ending} you"));
    }
    if busy > 0 {
        parts.push(format!("{busy} working"));
    }
    let state = if needing > 0 {
        "needs"
    } else if busy > 0 {
        "working"
    } else {
        "quiet"
    };
    json!({
        "state": state,
        "count": count,
        "summary": parts.join(" · "),
        "unseen": list.iter().any(|x| x.session.unseen),
        "asked": needed_you,
        "questions": questions,
        "busy_text": busy_text(busy),
        "tooltip": tooltip(list, now),
    })
}

pub(super) fn busy_text(busy: usize) -> Option<String> {
    match busy {
        0 => None,
        1 => Some("Claude is still working · the laptop sleeps once it's done".into()),
        n => Some(format!(
            "Claude is working on {n} things · the laptop sleeps once they're done"
        )),
    }
}

fn tooltip(list: &[Shown], now: f64) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = list
        .iter()
        .take(TOOLTIP_SESSIONS)
        .map(|shown| {
            format!(
                "{} · {}",
                first_line(&shown.title, TOOLTIP_TITLE_CHARS),
                state_text(shown.session, now, shown.doing_now(), Elapsed::Shown)
            )
        })
        .collect();
    if list.len() > TOOLTIP_SESSIONS {
        lines.push(format!("and {} more", list.len() - TOOLTIP_SESSIONS));
    }
    lines.push("Right-click: go to the first".into());
    Some(lines.join("\n"))
}
