use std::collections::{BTreeSet, HashMap};

use serde_json::{Map, Value, json};

use super::look::{self, int, text};
use super::order;
use super::view::Service;
use crate::util::py;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct ChatKey {
    pub service: String,
    pub chat: String,
    pub parent: String,
}

impl ChatKey {
    pub(super) fn of_chat(service: &str, chat: &str) -> ChatKey {
        ChatKey {
            service: service.to_string(),
            chat: chat.to_string(),
            parent: String::new(),
        }
    }

    pub(super) fn is_replies(&self) -> bool {
        !self.parent.is_empty()
    }
}

pub(super) type Chat = Map<String, Value>;

pub(super) const YOU: &str = "you";
pub(super) const ALL: &str = "all";
pub(super) const CONNECTED: &str = "connected";

pub(super) fn key(chat: &Chat) -> ChatKey {
    ChatKey::of_chat(text(chat, "service"), text(chat, "id"))
}

pub(super) fn view_includes(view: &str, service: &str, hidden_in_all: &BTreeSet<String>) -> bool {
    view == YOU || view == service || (view == ALL && !hidden_in_all.contains(service))
}

fn ts(chat: &Chat) -> i64 {
    int(chat.get("ts"))
}

#[derive(Clone, Debug)]
pub(super) enum Shown {
    Flat(Vec<Chat>),
    Sections(Vec<(String, Vec<Chat>)>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    Heading(String),
    Chat(ChatKey),
}

#[derive(Clone, Debug, Default)]
pub(super) struct ChatList {
    limit: Option<usize>,
    pinned_first: bool,
    sectioned: bool,
    rows: HashMap<ChatKey, Chat>,
    made_order: Vec<ChatKey>,
    shown: Vec<Item>,
}

impl ChatList {
    pub(super) fn newest_first(limit: usize) -> ChatList {
        ChatList {
            limit: Some(limit),
            ..Default::default()
        }
    }

    pub(super) fn pinned_first() -> ChatList {
        ChatList {
            pinned_first: true,
            ..Default::default()
        }
    }

    pub(super) fn items(&self) -> &[Item] {
        &self.shown
    }

    #[cfg(test)]
    fn made_order(&self) -> &[ChatKey] {
        &self.made_order
    }

    pub(super) fn chat(&self, k: &ChatKey) -> Option<&Chat> {
        self.rows.get(k)
    }

    pub(super) fn has(&self, k: &ChatKey) -> bool {
        self.rows.contains_key(k)
    }

    pub(super) fn any_of(&self, service: &str) -> bool {
        self.made_order.iter().any(|k| k.service == service)
    }

    fn put(&mut self, chat: Chat) -> ChatKey {
        let k = key(&chat);
        if !self.rows.contains_key(&k) {
            self.made_order.push(k.clone());
        }
        self.rows.insert(k.clone(), chat);
        k
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.made_order.clear();
        self.shown.clear();
    }

    pub(super) fn show(&mut self, chats: Shown) {
        self.clear();
        let parts = match chats {
            Shown::Flat(c) => {
                self.sectioned = false;
                vec![(String::new(), c)]
            }
            Shown::Sections(s) => {
                self.sectioned = !s.is_empty();
                s
            }
        };
        for (heading, part) in parts {
            if !heading.is_empty() && !part.is_empty() {
                self.shown.push(Item::Heading(heading));
            }
            let kept = self.limit.unwrap_or(part.len());
            for chat in part.into_iter().take(kept) {
                let k = self.put(chat);
                self.shown.push(Item::Chat(k));
            }
        }
    }

    fn pinned(&self, chat: &Chat) -> bool {
        self.pinned_first && py::truthy_opt(chat.get("pinned"))
    }

    fn at(&self, k: &ChatKey) -> Option<usize> {
        self.shown
            .iter()
            .position(|i| matches!(i, Item::Chat(x) if x == k))
    }

    pub(super) fn update(&mut self, chat: Chat) -> bool {
        let k = key(&chat);
        let had_pinned = self.rows.get(&k).map(|row| self.pinned(row));
        if self.sectioned {
            if had_pinned.is_some() {
                self.rows.insert(k, chat);
            }
            return false;
        }
        let pinned = self.pinned(&chat);
        if pinned != had_pinned.unwrap_or(false) {
            return false;
        }
        if had_pinned.is_some() && pinned {
            self.rows.insert(k, chat);
            return true;
        }
        if had_pinned.is_some() {
            self.rows.insert(k.clone(), chat);
        } else {
            if self.is_full() && !self.let_oldest_go_for(&chat) {
                return true;
            }
            self.put(chat);
            self.shown.insert(0, Item::Chat(k.clone()));
        }
        self.move_by_time(&k);
        true
    }

    fn is_full(&self) -> bool {
        self.limit.is_some_and(|limit| self.rows.len() >= limit)
    }

    fn let_oldest_go_for(&mut self, chat: &Chat) -> bool {
        let mut oldest_at: Option<usize> = None;
        for (at, made) in self.made_order.iter().enumerate() {
            if oldest_at.is_none_or(|o| ts(&self.rows[made]) < ts(&self.rows[&self.made_order[o]]))
            {
                oldest_at = Some(at);
            }
        }
        let oldest_at = oldest_at.expect("a full list has rows");
        if ts(&self.rows[&self.made_order[oldest_at]]) >= ts(chat) {
            return false;
        }
        let oldest = self.made_order.remove(oldest_at);
        self.rows.remove(&oldest);
        self.made_order.retain(|made| *made != oldest);
        if let Some(i) = self.at(&oldest) {
            self.shown.remove(i);
        }
        true
    }

    fn move_by_time(&mut self, k: &ChatKey) {
        let chat = &self.rows[k];
        let mut before: Option<&ChatKey> = None;
        for other in &self.made_order {
            if other == k {
                continue;
            }
            let o = &self.rows[other];
            if self.pinned(o) {
                if before.is_none_or(|b| self.pinned(&self.rows[b])) {
                    before = Some(other);
                }
            } else if ts(o) > ts(chat)
                && before.is_none_or(|b| self.pinned(&self.rows[b]) || ts(o) < ts(&self.rows[b]))
            {
                before = Some(other);
            }
        }
        let before = before.cloned();
        let i = self.at(k).expect("an updated chat is shown");
        let item = self.shown.remove(i);
        let to = match before {
            Some(b) => self.at(&b).map_or(0, |j| j + 1),
            None => 0,
        };
        self.shown.insert(to, item);
    }

    pub(super) fn drop_service(&mut self, service: &str) {
        self.rows.retain(|k, _| k.service != service);
        self.made_order.retain(|k| k.service != service);
        self.shown
            .retain(|i| !matches!(i, Item::Chat(k) if k.service == service));
    }
}

#[cfg(test)]
fn tagged(row: &Value, service: &str) -> Option<Chat> {
    let mut chat = row.as_object()?.clone();
    chat.insert("service".into(), service.into());
    Some(chat)
}

pub(super) struct Window {
    pub shown: Shown,
    pub badges: bool,
    pub vacancy: Vacancy,
}

#[derive(Clone, Debug)]
pub(super) struct Vacancy {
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

pub(super) fn window(view: &str, query: &str, archived: bool, gathered: &[Chat]) -> Window {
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
    let others_unread = if quiet > 0 {
        format!("\n{quiet} other chats have something unread, in All.")
    } else {
        String::new()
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

pub(super) fn peek_sort(gathered: &[Chat]) -> Vec<Chat> {
    let mut chats = gathered.to_vec();
    chats.sort_by_key(|c| -ts(c));
    chats
}

pub(super) fn why_empty(services: &[&Service]) -> String {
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

fn services_for<'a>(
    view: &str,
    services: &[&'a Service],
    hidden_in_all: &BTreeSet<String>,
) -> Vec<&'a Service> {
    services
        .iter()
        .filter(|s| s.state() == CONNECTED && view_includes(view, &s.name, hidden_in_all))
        .copied()
        .collect()
}

pub(super) fn views(
    services: &[&Service],
    current: &str,
    hidden_in_all: &BTreeSet<String>,
) -> Vec<Option<Value>> {
    let accounts = services_for(YOU, services, hidden_in_all);
    let keys = shortcuts(services, hidden_in_all);
    let name = |view: &str| match view {
        YOU => "For you".to_string(),
        ALL => "All".to_string(),
        v => services
            .iter()
            .find(|s| s.name.to_lowercase() == v.to_lowercase())
            .map_or(v.to_string(), |s| s.shown_name(&accounts)),
    };
    let line = |view: &str, glyph: &str| {
        let n: i64 = if view == ALL {
            0
        } else {
            services_for(view, services, hidden_in_all)
                .iter()
                .map(|s| s.unread())
                .sum()
        };
        let app = look::app_of(view);
        let picture = services
            .iter()
            .find(|s| s.name == view)
            .map(|s| s.picture())
            .unwrap_or_default();
        let creates: Vec<Value> = app
            .creates
            .iter()
            .map(|create| json!({"label": create.label, "action": create.action}))
            .collect();
        Some(
            json!({"view": view, "glyph": glyph, "tint": app.tint, "name": name(view), "unread": if n != 0 { n.to_string() } else { String::new() },
                    "current": view == current, "in_all": !hidden_in_all.contains(view), "finds": app.finds, "compose": app.is_mail(),
                    "picture": picture, "replies": app.replies, "availability": app.availability, "pauses": app.pauses,
                    "creates": creates, "status_text": app.status_text, "key": keys.get(view).copied().unwrap_or_default()}),
        )
    };
    let mut out = vec![line(YOU, look::GLYPH_FOR_YOU), line(ALL, look::GLYPH_ALL)];
    if !accounts.is_empty() {
        out.push(None);
        for s in &accounts {
            out.push(line(&s.name, look::app_of(&s.name).glyph));
        }
    }
    out
}

pub(super) fn shortcuts(
    services: &[&Service],
    hidden_in_all: &BTreeSet<String>,
) -> HashMap<String, &'static str> {
    let accounts = services_for(YOU, services, hidden_in_all);
    [YOU, ALL]
        .into_iter()
        .chain(accounts.iter().map(|s| s.name.as_str()))
        .enumerate()
        .map(|(position, view)| (view.to_string(), order::shortcut(position)))
        .collect()
}

#[cfg(test)]
mod goldens;

#[cfg(test)]
mod tests;
