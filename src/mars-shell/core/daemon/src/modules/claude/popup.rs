use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use serde_json::Value;
use serde_json::json;

use super::jump;
use super::jump::InView;
use super::session::Session;
use super::session::Status;
use crate::modules::hypr::socket;
use crate::modules::notify::note::Note;
use crate::util::xdg;

const ASKING_PHRASES: [&str; 2] = ["Claude needs your permission", "Claude needs your input"];
const TERMINAL_APP: &str = "ghostty";
const VSCODE_APP_NAMES: [&str; 2] = ["vscode", "visual studio code"];
const VSCODE_APP_IDS: [&str; 2] = ["code", "code-oss"];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Spell {
    id: String,
    since_bits: u64,
}

impl Spell {
    #[must_use]
    pub(super) fn of(session: &Session) -> Spell {
        Spell {
            id: session.id.clone(),
            since_bits: session.since.to_bits(),
        }
    }
}

#[derive(Default)]
pub(super) struct Popup {
    primed: bool,
    dealt_with: HashSet<Spell>,
    on_card: HashSet<Spell>,
    known_to_you: HashSet<Spell>,
    known_kinds: Arc<Mutex<Vec<bool>>>,
    arrivals: u64,
}

fn asking(list: &[Session]) -> impl Iterator<Item = &Session> {
    list.iter().filter(|s| s.status == Status::Waiting)
}

impl Popup {
    #[must_use]
    pub(super) fn unnoticed<'a>(&self, list: &'a [Session]) -> Vec<&'a Session> {
        if !self.primed {
            return Vec::new();
        }
        asking(list)
            .filter(|s| !self.dealt_with.contains(&Spell::of(s)))
            .collect()
    }

    pub(super) fn notice(
        &mut self,
        list: &[Session],
        views: &HashMap<Spell, InView>,
        panel_open: bool,
    ) {
        let live: HashSet<Spell> = asking(list).map(Spell::of).collect();
        self.dealt_with.retain(|spell| live.contains(spell));
        self.on_card.retain(|spell| live.contains(spell));
        self.known_to_you.retain(|spell| live.contains(spell));
        let mut arrived = false;
        for spell in asking(list).map(Spell::of) {
            if !self.dealt_with.insert(spell.clone()) || !self.primed {
                continue;
            }
            let view = if panel_open {
                InView::Looking
            } else {
                views.get(&spell).copied().unwrap_or(InView::Elsewhere)
            };
            match view {
                InView::Looking => {
                    self.known_to_you.insert(spell);
                }
                InView::Fullscreen => {}
                InView::Elsewhere => {
                    self.on_card.insert(spell.clone());
                    self.known_to_you.insert(spell);
                    arrived = true;
                }
            }
        }
        self.primed = true;
        self.arrivals += u64::from(arrived);
        self.share_known_kinds(list);
    }

    pub(super) fn later(&mut self) {
        self.on_card.clear();
    }

    pub(super) fn went_to(&mut self, session: &Session) {
        self.on_card.remove(&Spell::of(session));
    }

    #[must_use]
    pub(super) fn topic(&self, list: &[Session]) -> Value {
        let rows: Vec<&str> = asking(list)
            .filter(|s| self.on_card.contains(&Spell::of(s)))
            .map(|s| s.id.as_str())
            .collect();
        let summary = match rows.len() {
            0 => String::new(),
            1 => "Needs you".into(),
            n => format!("{n} sessions need you"),
        };
        json!({"rows": rows, "summary": summary, "seq": self.arrivals})
    }

    pub(super) fn quieter(&self) -> impl Fn(&Note) -> Option<bool> + Send + Sync + 'static {
        let known_kinds = Arc::clone(&self.known_kinds);
        move |note| {
            let kinds = known_kinds.lock().unwrap_or_else(PoisonError::into_inner);
            already_known(note, &kinds)
        }
    }

    fn share_known_kinds(&self, list: &[Session]) {
        let kinds: Vec<bool> = asking(list)
            .filter(|s| self.known_to_you.contains(&Spell::of(s)))
            .map(Session::in_vscode)
            .collect();
        *self
            .known_kinds
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = kinds;
    }
}

pub(super) async fn views_of(asking: &[(Session, String)]) -> HashMap<Spell, InView> {
    if asking.is_empty() {
        return HashMap::new();
    }
    let active = socket::query("activewindow").await.unwrap_or(Value::Null);
    let clients = socket::query("clients").await.unwrap_or(Value::Null);
    let home = xdg::home().to_string_lossy().into_owned();
    asking
        .iter()
        .map(|(session, title)| {
            let view = jump::in_view(session, title, &active, &clients, &home);
            (Spell::of(session), view)
        })
        .collect()
}

fn sent_from_vscode(note: &Note) -> Option<bool> {
    let sender = format!("{} {}", note.app_id, note.app).to_lowercase();
    if sender.contains(TERMINAL_APP) {
        return Some(false);
    }
    let vscode = VSCODE_APP_NAMES.iter().any(|name| sender.contains(name))
        || VSCODE_APP_IDS.contains(&note.app_id.to_lowercase().as_str());
    vscode.then_some(true)
}

fn already_known(note: &Note, known_kinds: &[bool]) -> Option<bool> {
    let Some(from_vscode) = sent_from_vscode(note) else {
        return Some(false);
    };
    let text = format!("{} {}", note.summary, note.body_as_sent);
    if !ASKING_PHRASES.iter().any(|phrase| text.contains(phrase)) {
        return Some(false);
    }
    known_kinds.contains(&from_vscode).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::notify::note::{IconWearer, Sound};

    fn session(id: &str, status: &str, since_ms: u64, entrypoint: &str) -> Session {
        Session::parse(&json!({
            "pid": 1,
            "sessionId": id,
            "status": status,
            "statusUpdatedAt": since_ms,
            "entrypoint": entrypoint,
        }))
        .expect("a session file with a pid")
    }

    fn asks(id: &str, since_ms: u64) -> Session {
        session(id, "waiting", since_ms, "cli")
    }

    fn notice(popup: &mut Popup, list: &[Session], view: InView) {
        let views = list.iter().map(|s| (Spell::of(s), view)).collect();
        popup.notice(list, &views, false);
    }

    fn rows(popup: &Popup, list: &[Session]) -> Value {
        popup.topic(list)["rows"].clone()
    }

    fn note(app: &str, summary: &str) -> Note {
        Note {
            id: 1,
            app: app.into(),
            app_id: app.to_lowercase(),
            theme_icon: String::new(),
            icon_wearer: IconWearer::NoApp,
            summary: summary.into(),
            body_as_sent: String::new(),
            actions_but_default: vec![],
            default: false,
            urgency: 1,
            timeout: None,
            transient: false,
            resident: false,
            picture_file: None,
            code: None,
            arrived_epoch_s: 0.0,
            reply: None,
            reply_error: None,
            sound: Sound::Silent,
            answer_to: None,
        }
    }

    #[test]
    fn asks_already_waiting_at_start_are_left_to_the_bar() {
        let mut popup = Popup::default();
        let list = [asks("a", 1000)];
        notice(&mut popup, &list, InView::Elsewhere);
        assert_eq!(rows(&popup, &list), json!([]));
    }

    #[test]
    fn a_new_ask_comes_up_once_and_goes_when_answered() {
        let mut popup = Popup::default();
        notice(&mut popup, &[], InView::Elsewhere);
        let list = [asks("a", 1000)];
        notice(&mut popup, &list, InView::Elsewhere);
        assert_eq!(rows(&popup, &list), json!(["a"]));
        assert_eq!(popup.topic(&list)["summary"], "Needs you");
        assert_eq!(popup.topic(&list)["seq"], 1);
        popup.later();
        notice(&mut popup, &list, InView::Elsewhere);
        assert_eq!(rows(&popup, &list), json!([]));
        let answered = [session("a", "busy", 2000, "cli")];
        notice(&mut popup, &answered, InView::Elsewhere);
        let asks_again = [asks("a", 3000)];
        notice(&mut popup, &asks_again, InView::Elsewhere);
        assert_eq!(rows(&popup, &asks_again), json!(["a"]));
    }

    #[test]
    fn nothing_comes_up_for_a_chat_in_front_of_you_or_over_fullscreen() {
        for view in [InView::Looking, InView::Fullscreen] {
            let mut popup = Popup::default();
            notice(&mut popup, &[], InView::Elsewhere);
            let list = [asks("a", 1000)];
            notice(&mut popup, &list, view);
            assert_eq!(rows(&popup, &list), json!([]));
        }
    }

    #[test]
    fn the_notification_goes_only_when_the_ask_is_known_to_you() {
        let mut popup = Popup::default();
        let quieter = popup.quieter();
        let asking = note("Ghostty", "Claude needs your permission to use Bash");
        notice(&mut popup, &[], InView::Elsewhere);
        assert_eq!(quieter(&asking), None);
        notice(&mut popup, &[asks("a", 1000)], InView::Elsewhere);
        assert_eq!(quieter(&asking), Some(true));
        assert_eq!(
            quieter(&note("Ghostty", "Claude is waiting for your input")),
            Some(false)
        );
        assert_eq!(quieter(&note("Code", "Claude needs your permission")), None);
        assert_eq!(
            quieter(&note("Firefox", "Claude needs your permission")),
            Some(false)
        );
        notice(&mut popup, &[], InView::Elsewhere);
        assert_eq!(quieter(&asking), None);
    }
}
