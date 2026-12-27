use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::call_manner::PHONE_CALLS;
use super::chat_lists::Spec;
use super::chats::{self, ChatKey, Item};
use super::conversations::{Phase, waiting_model};
use super::view::{self, Service};
use super::{Reader, RecentChats, Tag, look, now_s, order, ringing, status};

const NOTIFY: &str = "notify";
const RECENT: u32 = 40;
const RECENT_SETTLE: Duration = Duration::from_secs(3);
pub(super) const STATUS_TICK: Duration = Duration::from_mins(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Presence {
    Here,
    Gone,
}

impl Reader {
    pub(super) fn services(&self) -> Vec<&Service> {
        self.call_sources()
            .into_iter()
            .filter(|s| s.has_chats())
            .collect()
    }

    pub(super) fn call_sources(&self) -> Vec<&Service> {
        let mut services: Vec<&Service> = self.daemons.values().map(|d| &d.service).collect();
        services.sort_by(|a, b| order::in_order(&self.order, &a.name, &b.name));
        services
    }

    pub(super) fn connected(&self, name: &str) -> bool {
        self.daemons
            .get(name)
            .is_some_and(|d| d.service.has_chats() && d.service.state() == chats::CONNECTED)
    }

    pub(super) fn bus_of(&self, name: &str) -> Option<String> {
        self.daemons.get(name).map(|d| d.service.bus.clone())
    }

    pub(super) fn status_services(&self) -> Vec<String> {
        self.services()
            .iter()
            .filter(|s| s.state() == chats::CONNECTED && look::app_of(&s.name).status)
            .map(|s| s.name.clone())
            .collect()
    }

    pub(super) fn publish_services(&mut self) {
        self.phone_follows();
        self.follow_accounts();
        self.publish_accounts();
        let list = self.services();
        self.ctx
            .list("inbox.services", list.iter().map(|s| s.row()).collect());
        self.ctx.state("inbox.bar", view::bar(&list));
        self.publish_call();
        let list = self.services();
        let views: Vec<Value> = chats::views(&list, "", &self.hidden_in_all)
            .into_iter()
            .chain(chats::calls_lines(self.phone.state.as_ref()))
            .map(|line| {
                line.map_or(Value::Null, |mut line| {
                    line.as_object_mut()
                        .expect("a switcher line is an object")
                        .remove("current");
                    line
                })
            })
            .collect();
        self.ctx.state(
            "inbox.overview",
            json!({"empty": chats::why_empty(&list), "views": views,
                   "status_services": self.status_services()}),
        );
    }

    pub(super) fn publish_call(&mut self) {
        let calls = view::calls_most_pressing_first(&self.call_sources());
        self.count_phone_calls(&calls);
        let told = self
            .held_calls
            .told(self.ctx.hub.get(NOTIFY).as_ref(), calls);
        self.ring_for(told.rings_for);
        self.ctx.state("inbox.call", told.card);
    }

    fn count_phone_calls(&mut self, calls: &[Value]) {
        let known: BTreeSet<String> = calls
            .iter()
            .filter(|call| call["phone"] == true)
            .map(ringing::id)
            .collect();
        self.phone_calls_counted.retain(|id| known.contains(id));
        for call in calls.iter().filter(|call| call["phone"] == true) {
            if let Some(id) = ringing::ringing_of(call)
                && self.phone_calls_counted.insert(id)
            {
                self.count_phone_call();
            }
        }
    }

    fn count_phone_call(&self) {
        let from = json!({"key": PHONE_CALLS, "name": "Phone Calls", "icon": "call-start"});
        if !self.ctx.hub.tell(NOTIFY, "notify.count", from) {
            log::debug!("inbox: no notify module to count a phone call");
        }
    }

    pub(super) fn service_changed(&mut self, name: &str, presence: Presence) {
        self.publish_services();
        self.recent_follows(name, presence);
        self.views_follow(name, presence);
        self.conversations_follow(name, presence);
        self.me_follows(name);
        self.settle_pauses();
        if presence == Presence::Gone {
            self.book.drop_service(name);
            self.publish_status();
        } else if self.window_shown && self.connected(name) && look::app_of(name).status {
            self.load_status(name);
        }
    }

    fn recent_follows(&mut self, name: &str, presence: Presence) {
        if presence == Presence::Gone {
            self.recent.retain(|r| r.service != name);
            self.recent_at.remove(name);
            self.publish_recent();
            return;
        }
        if !self.connected(name) || self.recent.iter().any(|r| r.service == name) {
            return;
        }
        let at = self
            .recent
            .iter()
            .position(|r| r.service.as_str() > name)
            .unwrap_or(self.recent.len());
        self.recent.insert(
            at,
            RecentChats {
                service: name.to_string(),
                chats: Vec::new(),
            },
        );
        self.recent_at.insert(name.to_string(), Instant::now());
    }

    fn views_follow(&mut self, name: &str, presence: Presence) {
        let connected = self.connected_names();
        let here = self.connected(name);
        for topic in self.topic_names() {
            let in_spec = self.in_spec(&topic, name);
            let v = self
                .views
                .get_mut(&topic)
                .expect("a listed topic is a view");
            match &v.spec {
                Spec::Peek { .. } => {
                    if connected != v.listed {
                        self.load(&topic);
                    } else if !v.list.items().iter().any(|i| matches!(i, Item::Chat(_))) {
                        self.publish_view(&topic);
                    }
                }
                Spec::Window { .. } => {
                    if presence == Presence::Gone || (!here && v.list.any_of(name)) {
                        v.list.drop_service(name);
                        self.publish_view(&topic);
                    } else if here && !v.list.any_of(name) && in_spec {
                        self.load(&topic);
                    }
                }
            }
        }
    }

    fn conversations_follow(&mut self, name: &str, presence: Presence) {
        let keys: Vec<ChatKey> = self
            .conversations
            .keys()
            .filter(|k| k.service == name)
            .cloned()
            .collect();
        for key in keys {
            if presence == Presence::Here {
                self.open_conversation(&key);
                continue;
            }
            let conversation = self
                .conversations
                .get_mut(&key)
                .expect("a listed key is a conversation");
            conversation.model = waiting_model(&key, self.tz.clone());
            conversation.phase = Phase::Waiting;
            conversation.chat_again = None;
            conversation.chat_wait = Duration::ZERO;
            self.publish_conversation(&key);
        }
    }

    fn in_spec(&self, topic: &str, service: &str) -> bool {
        match self.views.get(topic).map(|v| &v.spec) {
            Some(Spec::Window { view, .. }) => {
                chats::view_includes(view, service, &self.hidden_in_all)
            }
            Some(Spec::Peek { .. }) => true,
            None => false,
        }
    }

    pub(super) fn publish_recent(&self) {
        let mut rows = Vec::new();
        let mut services: Vec<&RecentChats> = self.recent.iter().collect();
        services.sort_by(|a, b| order::in_order(&self.order, &a.service, &b.service));
        for recent in services {
            for chat in &recent.chats {
                let mut row = chat.clone();
                row.insert("calls".into(), look::can_call(&recent.service, chat).into());
                row.insert("chat".into(), chat.get("id").cloned().unwrap_or_default());
                row.insert(
                    "id".into(),
                    format!("{}/{}", recent.service, look::text(chat, "id")).into(),
                );
                row.insert("service".into(), recent.service.clone().into());
                rows.push(Value::Object(row));
            }
        }
        self.ctx.list("inbox.recent", rows);
    }

    pub(super) fn ask_recent_soon(&mut self, service: &str) {
        if !self.recent_at.contains_key(service) && self.recent.iter().any(|r| r.service == service)
        {
            self.recent_at
                .insert(service.to_string(), Instant::now() + RECENT_SETTLE);
        }
    }

    pub(super) fn ask_recent_due(&mut self, now: Instant) {
        let due: Vec<String> = self
            .recent_at
            .extract_if(|_, at| *at <= now)
            .map(|(service, _)| service)
            .collect();
        for service in due {
            if self.connected(&service) {
                let tag = Tag::Recent {
                    service: service.clone(),
                };
                self.ask(&service, "ListChats", vec![RECENT.into(), "".into()], tag);
            }
        }
    }

    pub(super) fn got_recent(&mut self, service: &str, chats: Vec<serde_json::Map<String, Value>>) {
        if let Some(recent) = self.recent.iter_mut().find(|r| r.service == service) {
            recent.chats = chats;
            self.publish_recent();
        }
    }

    pub(super) fn load_status(&self, service: &str) {
        self.ask(
            service,
            "ListMessages",
            vec![
                status::STATUS_CHAT.into(),
                0.into(),
                status::POSTS_ASKED.into(),
            ],
            Tag::Posts {
                service: service.into(),
            },
        );
        self.ask(
            service,
            "MutedStatuses",
            vec![],
            Tag::Muted {
                service: service.into(),
            },
        );
    }

    pub(super) fn publish_status(&mut self) {
        let now = now_s();
        for poster in self.book.faces_to_ask(now) {
            self.ask(
                &poster.service.clone(),
                "GetChat",
                vec![poster.sender.clone().into()],
                Tag::Face { poster },
            );
        }
        let rows = self
            .book
            .people(now)
            .iter()
            .map(|person| {
                let mut row = person.row(now);
                if person.me {
                    row["text_posts"] = look::app_of(&person.service).status_text.into();
                }
                row
            })
            .collect();
        self.ctx.list("inbox.status", rows);
    }
}
