use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::chats::ChatKey;
use super::thread::{self, Call, Thread};
use super::{Reader, Tag, look, now_s, obj, replies_rows};
use crate::util::py;

const PINS_WAIT: Duration = Duration::from_millis(400);
const VIEWING_EVERY: Duration = Duration::from_secs(20);
const THREAD: &str = "inbox.thread/";
const REPLIES: &str = "inbox.replies/";
const REPLIES_HEAD: &str = "inbox.replies_head/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Waiting,
    AskedForChat,
    Open,
}

pub(super) struct Conversation {
    pub model: Thread,
    pub topics: BTreeSet<String>,
    pub phase: Phase,
    pub pins_at: Option<Instant>,
    pub viewing_at: Option<Instant>,
}

impl Conversation {
    pub(super) fn is_open(&self) -> bool {
        self.phase == Phase::Open
    }
}

fn unknown_chat(id: &str) -> Map<String, Value> {
    json!({"id": id}).as_object().cloned().unwrap_or_default()
}

pub(super) fn waiting_model(key: &ChatKey, tz: TimeZone) -> Thread {
    let mut model = Thread::new(unknown_chat(&key.chat), tz);
    model.parent.clone_from(&key.parent);
    model
}

pub(super) fn conversation_key(topic: &str, args: &[String]) -> Option<ChatKey> {
    let replies = topic.starts_with(REPLIES) || topic.starts_with(REPLIES_HEAD);
    match args {
        [service, chat, parent, ..] if replies => Some(ChatKey {
            service: service.clone(),
            chat: chat.clone(),
            parent: parent.clone(),
        }),
        [service, chat, ..] if !replies => Some(ChatKey::of_chat(service, chat)),
        _ => None,
    }
}

pub(super) fn forum_topic(topic: &str) -> Option<i64> {
    let rest = topic.strip_prefix("inbox.thread/")?;
    rest.splitn(3, '/').nth(2)?.parse().ok()
}

fn str_arg(args: &[Value], index: usize) -> &str {
    args.get(index).and_then(Value::as_str).unwrap_or_default()
}

impl Reader {
    pub(super) fn follow_conversation(&mut self, topic: &str, key: &ChatKey) {
        let head = self.held_parent(key);
        let tz = self.tz.clone();
        let conversation = self
            .conversations
            .entry(key.clone())
            .or_insert_with(|| Conversation {
                model: waiting_model(key, tz),
                topics: BTreeSet::new(),
                phase: Phase::Waiting,
                pins_at: None,
                viewing_at: None,
            });
        conversation.topics.insert(topic.to_string());
        if let Some(head) = head.filter(|_| !conversation.is_open()) {
            conversation.model.set_head(head);
        }
        if let Some(forum) = forum_topic(topic) {
            self.ask(
                &key.service,
                "ViewingTopic",
                vec![key.chat.clone().into(), forum.into()],
                Tag::Told,
            );
        }
        self.publish_conversation(key);
        self.open_conversation(key);
    }

    pub(super) fn open_conversation(&mut self, key: &ChatKey) {
        if !self.connected(&key.service) {
            return;
        }
        let Some(conversation) = self.conversations.get_mut(key) else {
            return;
        };
        if conversation.phase != Phase::Waiting {
            return;
        }
        conversation.phase = Phase::AskedForChat;
        self.ask(
            &key.service,
            "GetChat",
            vec![key.chat.clone().into()],
            Tag::Chat { key: key.clone() },
        );
    }

    pub(super) fn got_chat(&mut self, key: &ChatKey, chat: Option<Map<String, Value>>) {
        let tz = self.tz.clone();
        let account = self
            .daemons
            .get(&key.service)
            .map(|d| d.service.account())
            .unwrap_or_default();
        let Some(conversation) = self.conversations.get_mut(key) else {
            return;
        };
        let chat = chat.filter(|c| !c.is_empty()).unwrap_or_else(|| {
            json!({"id": key.chat, "name": key.chat.split('@').next().unwrap_or(""), "group": key.chat.ends_with("@g.us"), "missing": true})
                .as_object()
                .cloned()
                .unwrap_or_default()
        });
        let mut chat = chat;
        if chat
            .get("name")
            .and_then(Value::as_str)
            .is_none_or(|name| name.trim().is_empty())
        {
            let readable = key.chat.split('@').next().unwrap_or(key.chat.as_str());
            chat.insert("name".into(), readable.into());
        }
        let mut model = Thread::new(chat, tz);
        model.carry_over(&conversation.model);
        model.account = account;
        conversation.model = model;
        conversation.model.open();
        conversation.phase = Phase::Open;
        self.run_calls(key);
        self.publish_conversation(key);
    }

    pub(super) fn run_calls(&mut self, key: &ChatKey) {
        let Some(conversation) = self.conversations.get_mut(key) else {
            return;
        };
        let calls: Vec<Call> = conversation.model.calls.drain(..).collect();
        let maps_wanted: Vec<(f64, f64)> = calls
            .iter()
            .filter_map(|call| match call {
                Call::MapTiles {
                    latitude,
                    longitude,
                } => Some((*latitude, *longitude)),
                _ => None,
            })
            .collect();
        for call in &calls {
            if let Call::Viewing(attended) = call {
                conversation.viewing_at = attended.then(|| Instant::now() + VIEWING_EVERY);
            }
        }
        for call in calls {
            self.make_call(key, call);
        }
        for (latitude, longitude) in maps_wanted {
            self.want_tiles(latitude, longitude);
        }
    }

    fn make_call(&self, key: &ChatKey, call: Call) {
        let (service, chat) = (key.service.as_str(), Value::from(key.chat.as_str()));
        let parent = Value::from(key.parent.as_str());
        let replies = key.is_replies();
        match call {
            Call::Messages {
                serial,
                before,
                kind,
            } => {
                let (method, mut args) = if replies {
                    ("ListReplies", vec![chat, parent])
                } else {
                    ("ListMessages", vec![chat])
                };
                args.extend([before.into(), thread::PAGE.into()]);
                let tag = Tag::Page {
                    key: key.clone(),
                    serial,
                    kind,
                };
                self.ask(service, method, args, tag);
            }
            Call::Pins { serial } => self.ask(
                service,
                "Pins",
                vec![chat],
                Tag::Pins {
                    key: key.clone(),
                    serial,
                },
            ),
            Call::Media { serial, id, made } => self.ask(
                service,
                "Media",
                vec![chat, id.clone().into()],
                Tag::Media {
                    key: key.clone(),
                    serial,
                    id,
                    made,
                },
            ),
            Call::Viewing(true) if replies => {
                self.ask(service, "ViewingReplies", vec![chat, parent], Tag::Told);
            }
            Call::Viewing(false) if replies => self.tell_no_replies_viewed(service),
            Call::Viewing(attended) => {
                let on_screen = if attended { chat } else { "".into() };
                self.ask(service, "Viewing", vec![on_screen], Tag::Told);
            }
            Call::MoreHistory => self.ask(service, "MoreHistory", vec![chat], Tag::Told),
            Call::MarkRead if replies => {
                self.ask(service, "MarkRepliesRead", vec![chat, parent], Tag::Told);
            }
            Call::MarkRead => self.ask(service, "MarkRead", vec![chat], Tag::Told),
            Call::MapTiles { .. } => {}
        }
    }

    pub(super) fn tell_no_replies_viewed(&self, service: &str) {
        self.ask(
            service,
            "ViewingReplies",
            vec!["".into(), "".into()],
            Tag::Told,
        );
    }

    fn held_parent(&self, key: &ChatKey) -> Option<Map<String, Value>> {
        if !key.is_replies() {
            return None;
        }
        let own = ChatKey::of_chat(&key.service, &key.chat);
        if let Some(held) = self
            .conversations
            .get(&own)
            .and_then(|c| c.model.held(&key.parent))
        {
            return Some(held.clone());
        }
        let newest =
            |m: &&Map<String, Value>| (look::int(m.get("last_reply")), look::int(m.get("replies")));
        self.conversations
            .iter()
            .filter(|(other, _)| other.service == key.service && !other.is_replies())
            .filter_map(|(_, c)| c.model.held(&key.parent))
            .filter(|m| look::text(m, "origin") == key.chat)
            .max_by_key(newest)
            .cloned()
    }

    pub(super) fn publish_conversation(&self, key: &ChatKey) {
        let Some(conversation) = self.conversations.get(key) else {
            return;
        };
        let now = now_s();
        for topic in &conversation.topics {
            if topic.starts_with(THREAD) || topic.starts_with(REPLIES) {
                let rows = if conversation.is_open() {
                    conversation.model.rows(now, &self.maps, forum_topic(topic))
                } else {
                    Vec::new()
                };
                self.ctx.list(topic, rows);
                continue;
            }
            let mut state = if topic.starts_with(REPLIES_HEAD) {
                conversation.model.replies_state()
            } else {
                let app = look::app_of(&key.service);
                let mut state = conversation.model.state();
                state["calls"] =
                    (app.calls && !py::truthy_opt(conversation.model.chat.get("group"))).into();
                state["replies"] = app.replies.into();
                state["schedules"] = app.schedules.into();
                state["huddle"] = py::truthy_opt(conversation.model.chat.get("huddle")).into();
                state["readonly"] = py::truthy_opt(conversation.model.chat.get("readonly")).into();
                state["missing"] = py::truthy_opt(conversation.model.chat.get("missing")).into();
                self.dress_chat_state(key, &conversation.model.chat, &mut state);
                state
            };
            if !conversation.is_open() {
                state["loading"] = true.into();
                let waiting = if self.daemons.contains_key(&key.service) {
                    "connecting"
                } else {
                    "service"
                };
                state["waiting"] = waiting.into();
            }
            self.ctx.state(topic, state);
        }
    }

    pub(super) fn conversation_signal(&mut self, service: &str, name: &str, args: &[Value]) {
        match name {
            "Message" => {
                for key in self.message_keys(service, args) {
                    self.open_conversation_signal(&key, name, args);
                }
            }
            "Activity" => {
                let parent = args.get(1).and_then(|a| a.get("parent"));
                let key = ChatKey {
                    service: service.to_string(),
                    chat: str_arg(args, 0).to_string(),
                    parent: parent.and_then(Value::as_str).unwrap_or_default().into(),
                };
                self.open_conversation_signal(&key, name, args);
            }
            "Deleted" | "Status" | "Presence" | "Progress" => {
                for key in self.keys_of_chat(service, str_arg(args, 0)) {
                    self.open_conversation_signal(&key, name, args);
                }
            }
            "History" => self.history_reached(service, str_arg(args, 0)),
            "ChatChanged" => {
                let chat = args
                    .first()
                    .and_then(|c| c.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let key = ChatKey::of_chat(service, chat);
                let Some(conversation) = self.conversations.get_mut(&key).filter(|c| c.is_open())
                else {
                    return;
                };
                conversation.pins_at = Some(Instant::now() + PINS_WAIT);
                let changed = args
                    .first()
                    .and_then(Value::as_object)
                    .is_some_and(|chat| conversation.model.chat_changed(chat));
                if changed {
                    self.publish_conversation(&key);
                }
            }
            _ => {}
        }
    }

    fn keys_of_chat(&self, service: &str, chat: &str) -> Vec<ChatKey> {
        self.conversations
            .keys()
            .filter(|k| k.service == service && k.chat == chat)
            .cloned()
            .collect()
    }

    fn message_keys(&self, service: &str, args: &[Value]) -> Vec<ChatKey> {
        let chat = str_arg(args, 0);
        let Some(message) = args.get(1).and_then(Value::as_object) else {
            return Vec::new();
        };
        let parent = replies_rows::parent_of(message);
        let in_chat = parent.is_empty() || py::truthy_opt(message.get("in_chat"));
        let id = look::text(message, "id");
        self.keys_of_chat(service, chat)
            .into_iter()
            .filter(|k| match k.parent.as_str() {
                "" => in_chat,
                of => of == parent || (parent.is_empty() && of == id),
            })
            .collect()
    }

    fn open_conversation_signal(&mut self, key: &ChatKey, name: &str, args: &[Value]) {
        let now = Instant::now();
        let Some(conversation) = self.conversations.get_mut(key).filter(|c| c.is_open()) else {
            return;
        };
        let model = &mut conversation.model;
        match name {
            "Message" => {
                if let Some(message) = args.get(1).and_then(obj) {
                    model.message(message);
                }
            }
            "Deleted" => model.deleted(str_arg(args, 1)),
            "Status" => model.status(str_arg(args, 1), look::int(args.get(2))),
            "Progress" => {
                let (done, total) = (look::int(args.get(2)), look::int(args.get(3)));
                if !model.progress(str_arg(args, 1), done, total) {
                    return;
                }
            }
            "Activity" => {
                if let Some(activity) = args.get(1).and_then(Value::as_object) {
                    model.about.activity(activity, now);
                }
            }
            _ => model.about.seen(
                py::truthy_opt(args.get(1)),
                look::int(args.get(2)),
                now_s(),
                &self.tz,
            ),
        }
        self.run_calls(key);
        self.publish_conversation(key);
    }

    fn history_reached(&mut self, service: &str, chat: &str) {
        let keys: Vec<ChatKey> = self
            .conversations
            .keys()
            .filter(|k| k.service == service)
            .cloned()
            .collect();
        for key in keys {
            let conversation = self
                .conversations
                .get_mut(&key)
                .expect("a listed key is a conversation");
            if conversation.is_open() && conversation.model.history(chat) {
                self.run_calls(&key);
                self.publish_conversation(&key);
            }
        }
    }

    pub(super) fn tick_conversations(&mut self, now: Instant) {
        for key in self.conversation_keys() {
            let conversation = self
                .conversations
                .get_mut(&key)
                .expect("a listed key is a conversation");
            let mut changed = conversation.model.about.lapse(now);
            if conversation.viewing_at.is_some_and(|at| at <= now) {
                conversation.model.calls.push(Call::Viewing(true));
                self.run_calls(&key);
            }
            let conversation = self
                .conversations
                .get_mut(&key)
                .expect("a listed key is a conversation");
            if conversation.pins_at.is_some_and(|at| at <= now) {
                conversation.pins_at = None;
                conversation.model.calls.push(Call::Pins {
                    serial: conversation.model.serial,
                });
                self.run_calls(&key);
                changed = true;
            }
            if changed {
                self.publish_conversation(&key);
            }
        }
    }
}
