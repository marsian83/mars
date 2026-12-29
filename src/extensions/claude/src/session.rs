use std::cmp::Ordering;

use mars_ext::util::py;
use serde_json::Value;

const FRESH_WITHIN_S: f64 = 2.0;
const MS_PER_S: f64 = 1000.0;
const REMOTE_CONTROL_ENTRYPOINT: &str = "sdk-cli";
const WEB_PAGE: &str = "https://claude.ai/code/session_";
const WEB_ID_PREFIXES: [&str; 2] = ["session_", "cse_"];
const PERMISSION_PROMPT: &str = "permission prompt";
const DIALOG_OPEN: &str = "dialog open";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Busy,
    Waiting,
    Idle,
}

impl Status {
    #[must_use]
    pub(super) fn name(self) -> &'static str {
        match self {
            Status::Busy => "busy",
            Status::Waiting => "waiting",
            Status::Idle => "idle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ListRank {
    AsksYou,
    FinishedUnseen,
    Working,
    Rest,
}

#[derive(Clone, Debug)]
pub(super) struct Session {
    pub pid: i32,
    pub id: String,
    pub cwd: String,
    pub started: f64,
    pub status: Status,
    pub waiting_for: String,
    pub since: f64,
    pub entrypoint: String,
    pub web_id: String,
    pub name: String,
    pub named_by_user: bool,
    pub proc_start: String,
    pub unseen: bool,
    pub host: String,
}

#[must_use]
pub(super) fn shown_in_list(file: &Value) -> bool {
    let kind = file.get("kind").map_or(Some("interactive"), Value::as_str);
    kind == Some("interactive") && !file.get("spare").is_some_and(py::truthy)
}

fn pid_of(file: &Value) -> Option<i32> {
    match file.get("pid")? {
        Value::Number(number) => i32::try_from(number.as_i64()?).ok(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

impl Session {
    #[must_use]
    pub(super) fn parse(file: &Value) -> Option<Session> {
        let pid = pid_of(file)?;
        let text = |key: &str| {
            file.get(key)
                .filter(|v| py::truthy(v))
                .map(py::stringify)
                .unwrap_or_default()
        };
        let seconds = |key: &str| {
            file.get(key)
                .filter(|v| py::truthy(v))
                .and_then(Value::as_f64)
                .map(|ms| ms / MS_PER_S)
        };
        let status = match file.get("status").and_then(Value::as_str) {
            Some("busy") => Status::Busy,
            Some("waiting") => Status::Waiting,
            _ => Status::Idle,
        };
        Some(Session {
            pid,
            id: text("sessionId"),
            cwd: text("cwd"),
            started: seconds("startedAt").unwrap_or(0.0),
            status,
            waiting_for: text("waitingFor"),
            since: seconds("statusUpdatedAt")
                .or_else(|| seconds("startedAt"))
                .unwrap_or(0.0),
            entrypoint: text("entrypoint"),
            web_id: text("bridgeSessionId"),
            name: text("name"),
            named_by_user: file.get("nameSource").and_then(Value::as_str) == Some("user"),
            proc_start: text("procStart"),
            unseen: false,
            host: String::new(),
        })
    }

    #[must_use]
    pub(super) fn in_vscode(&self) -> bool {
        self.entrypoint.starts_with("claude-vscode")
    }

    #[must_use]
    pub(super) fn started_from_afar(&self) -> bool {
        self.entrypoint == REMOTE_CONTROL_ENTRYPOINT
    }

    #[must_use]
    pub(super) fn web_page(&self) -> Option<String> {
        let own = WEB_ID_PREFIXES
            .iter()
            .find_map(|prefix| self.web_id.strip_prefix(prefix))?;
        let plain = !own.is_empty() && own.bytes().all(|byte| byte.is_ascii_alphanumeric());
        plain.then(|| format!("{WEB_PAGE}{own}"))
    }

    #[must_use]
    pub(super) fn project(&self) -> String {
        let folder = self
            .cwd
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("");
        if !folder.is_empty() {
            folder.to_string()
        } else if !self.cwd.is_empty() {
            self.cwd.clone()
        } else {
            "~".into()
        }
    }

    #[must_use]
    pub(super) fn needs_you(&self) -> bool {
        self.status == Status::Waiting || self.unseen
    }

    #[must_use]
    pub(super) fn wants_permission(&self) -> bool {
        self.status == Status::Waiting && self.waiting_for == PERMISSION_PROMPT
    }

    #[must_use]
    pub(super) fn has_a_dialog_open(&self) -> bool {
        self.status == Status::Waiting && self.waiting_for == DIALOG_OPEN
    }

    #[must_use]
    pub(super) fn fresh(&self) -> bool {
        self.status == Status::Idle && self.since - self.started < FRESH_WITHIN_S
    }

    fn rank(&self) -> ListRank {
        if self.unseen {
            return ListRank::FinishedUnseen;
        }
        match self.status {
            Status::Waiting => ListRank::AsksYou,
            Status::Busy => ListRank::Working,
            Status::Idle => ListRank::Rest,
        }
    }

    fn same_chat_as(&self, other: &Session) -> bool {
        !self.id.is_empty() && self.id == other.id && self.host == other.host
    }

    fn stands_for_its_chat_over(&self, other: &Session) -> bool {
        let urgency = |session: &Session| match session.status {
            Status::Waiting => 2,
            Status::Busy => 1,
            Status::Idle => 0,
        };
        urgency(self)
            .cmp(&urgency(other))
            .then(self.since.total_cmp(&other.since))
            .then(self.pid.cmp(&other.pid))
            .is_gt()
    }

    fn time_order_key(&self) -> f64 {
        if self.rank() == ListRank::AsksYou {
            self.since
        } else {
            -self.since
        }
    }

    #[must_use]
    pub(super) fn order(a: &Session, b: &Session) -> Ordering {
        a.rank()
            .cmp(&b.rank())
            .then(
                a.time_order_key()
                    .partial_cmp(&b.time_order_key())
                    .unwrap_or(Ordering::Equal),
            )
            .then(a.pid.cmp(&b.pid))
    }
}

#[must_use]
pub(super) fn one_per_chat(sessions: Vec<Session>) -> Vec<Session> {
    let mut chats: Vec<Session> = Vec::with_capacity(sessions.len());
    for session in sessions {
        match chats.iter_mut().find(|chat| chat.same_chat_as(&session)) {
            Some(chat) if session.stands_for_its_chat_over(chat) => *chat = session,
            Some(_) => {}
            None => chats.push(session),
        }
    }
    chats
}
