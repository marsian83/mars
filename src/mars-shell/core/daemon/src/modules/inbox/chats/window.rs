use super::super::look;
use super::super::view::Service;
use super::{ALL, CONNECTED, Chat, Shown, YOU, ts};
use crate::util::py;

pub(crate) struct Window {
    pub shown: Shown,
    pub badges: bool,
    pub vacancy: Vacancy,
}

#[derive(Clone, Debug)]
pub(crate) struct Vacancy {
    pub text: String,
    pub shown: bool,
}

fn window_sort(gathered: &[Chat]) -> Vec<Chat> {
    let mut chats = gathered.to_vec();
    chats.sort_by_key(|c| {
        let pinned = py::truthy_opt(c.get("pinned"));
        (!pinned, if pinned { 0 } else { -ts(c) })
    });
    chats
}

pub(crate) fn window(view: &str, query: &str, archived: bool, gathered: &[Chat]) -> Window {
    let chats = window_sort(gathered);
    let searching = !query.is_empty() || archived;
    let badges = view == YOU || view == ALL;
    if view == YOU && !searching {
        let (shown, vacancy) = for_you(&chats);
        return Window {
            shown,
            badges,
            vacancy,
        };
    }
    let text = if searching {
        "Nothing found."
    } else {
        "No chats here."
    };
    let vacancy = Vacancy {
        text: text.into(),
        shown: chats.is_empty(),
    };
    Window {
        shown: Shown::Flat(chats),
        badges,
        vacancy,
    }
}

fn newest_first(chats: Vec<&Chat>) -> Vec<Chat> {
    let mut chats: Vec<Chat> = chats.into_iter().cloned().collect();
    chats.sort_by_key(|c| -ts(c));
    chats
}

fn for_you(chats: &[Chat]) -> (Shown, Vacancy) {
    let waiting: Vec<&Chat> = chats.iter().filter(|c| look::for_you(c)).collect();
    let names_you =
        |c: &&Chat| py::truthy_opt(c.get("mentioned")) && py::truthy_opt(c.get("group"));
    let (mentions, people): (Vec<&Chat>, Vec<&Chat>) = waiting.iter().copied().partition(names_you);
    let quiet = chats
        .iter()
        .filter(|c| {
            (py::truthy_opt(c.get("unread")) || py::truthy_opt(c.get("marked")))
                && !look::for_you(c)
        })
        .count();
    let nothing_waits = if waiting.is_empty() {
        "Nothing waits for you."
    } else {
        ""
    };
    let others_unread = match quiet {
        0 => String::new(),
        1 => "\n1 other chat has something unread, in All.".into(),
        _ => format!("\n{quiet} other chats have something unread, in All."),
    };
    let text = format!("{nothing_waits}{others_unread}");
    let shown = Shown::Sections(vec![
        ("Waiting for you".into(), newest_first(people)),
        ("Mentions".into(), newest_first(mentions)),
    ]);
    let vacancy = Vacancy {
        text,
        shown: waiting.is_empty() || quiet > 0,
    };
    (shown, vacancy)
}

pub(crate) fn peek_sort(gathered: &[Chat]) -> Vec<Chat> {
    let mut chats = gathered.to_vec();
    chats.sort_by_key(|c| -ts(c));
    chats
}

pub(crate) fn why_empty(services: &[&Service]) -> String {
    if services.is_empty() {
        return "No account yet.\nOpen Inbox to add one.".into();
    }
    if services.iter().any(|s| s.waits_for_you()) {
        return "Waiting to be linked.\nOpen Inbox to finish.".into();
    }
    if services.iter().all(|s| s.state() == "logged-out") {
        return "Signed out.\nOpen Inbox to link again.".into();
    }
    if !services.iter().any(|s| s.state() == CONNECTED) {
        return "Connecting…".into();
    }
    "No messages yet".into()
}
