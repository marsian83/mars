use serde_json::{Value, json};

use super::bridge::BridgeError;
use super::chats::ChatKey;
use super::status::{Face, PosterKey};
use super::thread::{PageKind, Pin};
use super::{Reader, Tag, bridge, look, obj, status};

const FIRST_LABEL: u64 = 1000;

fn strings(answer: Result<Value, BridgeError>) -> Vec<Value> {
    answer
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn folder_rows(service: &str, answer: Result<Value, BridgeError>) -> Vec<Value> {
    let mail = look::app_of(service).is_mail();
    let folders: Vec<Value> = strings(answer)
        .iter()
        .map(|folder| {
            let label = mail && folder[0].as_u64().is_some_and(|id| id >= FIRST_LABEL);
            json!({"id": folder[0].to_string(), "key": folder[0], "name": folder[1], "count": folder[2],
                   "label": label})
        })
        .collect();
    if folders.is_empty() {
        return folders;
    }
    let everything = if mail { "Inbox" } else { "All" };
    let mut rows =
        vec![json!({"id": "0", "key": 0, "name": everything, "count": 0, "label": false})];
    rows.extend(folders);
    rows
}

fn pins(answer: Result<Value, BridgeError>) -> Vec<Pin> {
    strings(answer)
        .iter()
        .filter_map(|pin| {
            Some(Pin {
                id: pin.get(0)?.as_str()?.to_string(),
                line: pin.get(1)?.as_str()?.to_string(),
            })
        })
        .collect()
}

impl Reader {
    pub(super) fn answer(&mut self, tag: Tag, answer: Result<Value, BridgeError>) {
        match tag {
            Tag::Told => {}
            Tag::Chats {
                topic,
                asking,
                service,
            } => self.on_chats(
                &topic,
                asking,
                &service,
                answer.map(bridge::rows).unwrap_or_default(),
            ),
            Tag::Recent { service } => {
                if let Ok(rows) = answer {
                    self.got_recent(&service, bridge::rows(rows));
                }
            }
            Tag::Chat { key } => self.chat_answered(&key, answer),
            Tag::Page { key, serial, kind } => self.got_page(&key, serial, kind, answer),
            Tag::Pins { key, serial } => self.got_pins(&key, serial, answer),
            Tag::Media {
                key,
                serial,
                id,
                made,
            } => {
                let Some(conversation) = self.conversations.get_mut(&key) else {
                    return;
                };
                let path = answer.ok().and_then(|v| v.as_str().map(String::from));
                conversation.model.fetched(serial, &id, made, path);
                self.run_calls(&key);
                self.publish_conversation(&key);
            }
            Tag::Posts { service } => {
                if let Ok(rows) = answer {
                    self.book.got(&service, bridge::rows(rows));
                    self.publish_status();
                }
            }
            Tag::Muted { service } => self.got_muted(&service, answer),
            Tag::Face { poster } => self.got_face(poster, answer),
            Tag::Workspaces { service } => self.got_workspaces(&service, answer),
            Tag::Availability { service } => self.got_availability(&service, answer),
            Tag::StatusChoices { service } => self.got_status_choices(&service, answer),
            Tag::EmojiFile { service, name } => self.got_emoji_file(&service, &name, answer),
            Tag::Paused {
                service,
                minutes,
                renewed,
            } => self.paused_answered(&service, minutes, renewed, &answer),
            Tag::Phone(asked) => self.phone_answered(asked, answer),
            Tag::Folders { topic, service } => {
                if self.folder_topics.contains_key(&topic) {
                    self.ctx.list(&topic, folder_rows(&service, answer));
                }
            }
        }
    }

    fn got_page(
        &mut self,
        key: &ChatKey,
        serial: u64,
        kind: PageKind,
        answer: Result<Value, BridgeError>,
    ) {
        let Some(conversation) = self.conversations.get_mut(key) else {
            return;
        };
        match answer {
            Ok(rows) => conversation.model.page(serial, bridge::rows(rows), kind),
            Err(_) => conversation.model.page_failed(serial, kind),
        }
        self.run_calls(key);
        self.publish_conversation(key);
    }

    fn got_muted(&mut self, service: &str, answer: Result<Value, BridgeError>) {
        let ids: Vec<String> = strings(answer)
            .iter()
            .filter_map(|id| id.as_str().map(String::from))
            .collect();
        self.book.got_muted(service, ids);
        self.publish_status();
    }

    fn got_pins(&mut self, key: &ChatKey, serial: u64, answer: Result<Value, BridgeError>) {
        let Some(conversation) = self
            .conversations
            .get_mut(key)
            .filter(|c| c.model.serial == serial)
        else {
            return;
        };
        conversation.model.pins = pins(answer);
        self.publish_conversation(key);
    }

    fn got_face(&mut self, poster: PosterKey, answer: Result<Value, BridgeError>) {
        let Some(chat) = answer.ok().and_then(|v| obj(&v)).filter(|c| !c.is_empty()) else {
            return;
        };
        let face = Face {
            name: look::text(&chat, "name").to_string(),
            picture: look::text(&chat, "picture").to_string(),
        };
        self.book.set_face(poster, face);
        self.publish_status();
    }

    pub(super) fn signal(&mut self, service: &str, name: &str, args: &[Value]) {
        self.ctx.event(
            "inbox",
            "inbox.signal",
            json!({"service": service, "name": name, "args": args}),
        );
        let chat_arg = args.first().and_then(Value::as_str).unwrap_or_default();
        match name {
            "Open" => self.ctx.event(
                "ui",
                "ui.open",
                json!({"panel": "inbox", "args": [service, chat_arg]}),
            ),
            "OpenReplies" => {
                let parent = args.get(1).and_then(Value::as_str).unwrap_or_default();
                self.ctx.event(
                    "ui",
                    "ui.open",
                    json!({"panel": "inbox", "args": [service, chat_arg, "replies", parent]}),
                );
            }
            "ChatChanged" => {
                self.ask_recent_soon(service);
                if let Some(mut chat) = args.first().and_then(obj) {
                    chat.insert("service".into(), service.into());
                    self.chat_availability_came(service, &chat);
                    self.chat_changed(&chat);
                }
            }
            "Availability" => {
                if let Some(came) = args.get(1).and_then(obj) {
                    self.availability_came(service, chat_arg, &came);
                }
                return;
            }
            "History" => {
                self.ask_recent_soon(service);
                if chat_arg.is_empty() {
                    for topic in self.topic_names() {
                        self.load(&topic);
                    }
                    self.ask_folders_again(service);
                    self.ask_emoji_files(service);
                }
            }
            "Message" if chat_arg == status::STATUS_CHAT => {
                if let Some(message) = args.get(1).and_then(obj) {
                    self.book.message(service, message);
                }
                self.publish_status();
                return;
            }
            "Deleted" if chat_arg == status::STATUS_CHAT => {
                let id = args.get(1).and_then(Value::as_str).unwrap_or_default();
                self.book.deleted(service, id);
                self.publish_status();
                return;
            }
            _ => {}
        }
        self.conversation_signal(service, name, args);
    }
}
