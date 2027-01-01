mod account_rows;
mod accounts;
mod acting;
mod availability;
mod bridge;
mod bubble;
mod call_manner;
mod channel_acts;
mod chat_acts;
mod chat_lists;
mod chat_marks;
mod chats;
mod choosing;
mod commands;
mod conversations;
mod daemons;
mod elsewhere;
mod hidden_in_all;
mod look;
mod mail;
mod mail_acts;
mod markup;
mod me;
mod message_acts;
mod named_file;
mod new_replies;
mod order;
mod pause_ask;
mod pauses;
mod phone;
mod places;
mod reads;
mod replies;
mod replies_rows;
mod ringing;
mod saved;
mod saving;
mod services;
mod status;
mod thread;
mod typing;
mod video_stills;
mod view;
mod watching;
mod web_addresses;
mod workspaces;

use self::bridge::BridgeError;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use mars_core_proto::Kind;
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use zbus::Connection;

use crate::mailbox::Reply;
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::util::machine_zone::machine_zone;
use crate::util::send_if_listening;
use chat_lists::ChatsView;
use chats::{Chat, ChatKey};
use conversations::Conversation;
use status::PosterKey;
use thread::PageKind;
use view::Service;

const WAITS_ON_A_PERSON_OR_A_DOWNLOAD: [&str; 5] = [
    "inbox.choose_file",
    "inbox.pick_file",
    "inbox.save_as",
    "inbox.fetch",
    "inbox.media",
];

pub struct Inbox;

impl Module for Inbox {
    fn id(&self) -> &'static str {
        "inbox"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("inbox.services".into(), Kind::List),
            ("inbox.bar".into(), Kind::State),
            ("inbox.accounts".into(), Kind::State),
            ("inbox.call".into(), Kind::State),
            ("inbox.phone".into(), Kind::State),
            (phone::CALLS.into(), Kind::List),
            (phone::PEOPLE.into(), Kind::List),
            (format!("{}/*", phone::PEOPLE), Kind::List),
            ("inbox.overview".into(), Kind::State),
            ("inbox.recent".into(), Kind::List),
            ("inbox.status".into(), Kind::List),
            ("inbox.chats/*".into(), Kind::List),
            ("inbox.thread/*".into(), Kind::List),
            ("inbox.replies/*".into(), Kind::List),
            ("inbox.replies_head/*".into(), Kind::State),
            ("inbox.chat/*".into(), Kind::State),
            ("inbox.folders/*".into(), Kind::List),
            ("inbox.me/*".into(), Kind::State),
            ("inbox.chat_marks/*".into(), Kind::State),
            (pause_ask::PAUSE_ASK.into(), Kind::State),
            ("inbox".into(), Kind::Events),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (!WAITS_ON_A_PERSON_OR_A_DOWNLOAD.contains(&verb)).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { daemons::run(ctx).await })
    }
}

#[derive(Clone, Debug)]
enum Tag {
    Told,
    Chats {
        topic: String,
        asking: u64,
        service: String,
    },
    Recent {
        service: String,
    },
    Chat {
        key: ChatKey,
    },
    Page {
        key: ChatKey,
        serial: u64,
        kind: PageKind,
    },
    Pins {
        key: ChatKey,
        serial: u64,
    },
    Media {
        key: ChatKey,
        serial: u64,
        id: String,
        made: u64,
    },
    Posts {
        service: String,
    },
    Muted {
        service: String,
    },
    Face {
        poster: PosterKey,
    },
    Folders {
        topic: String,
        service: String,
    },
    Workspaces {
        service: String,
    },
    Availability {
        service: String,
    },
    StatusChoices {
        service: String,
    },
    EmojiFile {
        service: String,
        name: String,
    },
    Paused {
        service: String,
        minutes: u32,
        renewed: Option<pauses::Ours>,
    },
    Phone(phone::PhoneAsked),
}

struct DaemonProps {
    owner: String,
    props: Map<String, Value>,
}

enum Ev {
    Asked {
        service: String,
        generation: u64,
        got: Option<DaemonProps>,
    },
    Answer(Tag, Result<Value, BridgeError>),
    Tile(places::TileCame),
    Qr {
        name: String,
        code: String,
        rows: Vec<String>,
    },
    AccountDone {
        id: String,
        name: String,
        removing: bool,
        ok: bool,
    },
    Acted {
        acted: acting::Acted,
        answer: Result<Value, BridgeError>,
        reply: Reply,
    },
    Details {
        key: ChatKey,
        answer: Result<Value, BridgeError>,
        reply: Reply,
    },
    PauseToast {
        id: u32,
    },
    FirstFrame {
        key: ChatKey,
        sending: String,
        still: String,
    },
    SavePicked {
        key: ChatKey,
        id: String,
    },
}

struct Daemon {
    service: Service,
    owner: String,
    generation: u64,
}

struct RecentChats {
    service: String,
    chats: Vec<Chat>,
}

struct Reader {
    ctx: Ctx,
    conn: Connection,
    tx: mpsc::UnboundedSender<Ev>,
    tz: TimeZone,
    daemons: BTreeMap<String, Daemon>,
    views: BTreeMap<String, ChatsView>,
    folder_topics: BTreeMap<String, String>,
    conversations: BTreeMap<ChatKey, Conversation>,
    recent: Vec<RecentChats>,
    recent_at: HashMap<String, Instant>,
    book: status::Book,
    window_shown: bool,
    status_at: Option<Instant>,
    asking: u64,
    maps: places::Maps,
    typing: BTreeMap<ChatKey, typing::Typing>,
    pending: account_rows::Pending,
    hidden_in_all: BTreeSet<String>,
    order: Vec<String>,
    watching: watching::Watching,
    own: me::OwnStatus,
    pauses: pauses::Pauses,
    ringer: ringing::Ringer,
    held_calls: call_manner::HeldBack,
    phone_calls_counted: BTreeSet<String>,
    writer: saved::Writer,
    phone: phone::PhoneData,
}

fn now_s() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn obj(v: &Value) -> Option<Map<String, Value>> {
    v.as_object().cloned()
}

impl Reader {
    fn new(ctx: Ctx, conn: Connection, tx: mpsc::UnboundedSender<Ev>) -> Reader {
        let saved = saved::load();
        let pauses = pauses::Pauses::new(&ctx.hub, saved.pause_with_dnd, saved.paused_for_dnd);
        let writer = saved::Writer::start(&ctx);
        let tz = machine_zone(&ctx.hub);
        Reader {
            ctx,
            conn,
            tx,
            tz,
            daemons: BTreeMap::new(),
            views: BTreeMap::new(),
            folder_topics: BTreeMap::new(),
            conversations: BTreeMap::new(),
            recent: Vec::new(),
            recent_at: HashMap::new(),
            book: status::Book::default(),
            window_shown: false,
            status_at: None,
            asking: 0,
            maps: places::Maps::new(),
            typing: BTreeMap::new(),
            pending: account_rows::Pending::default(),
            hidden_in_all: saved.hidden_in_all,
            order: saved.order,
            watching: watching::Watching::default(),
            own: me::OwnStatus::default(),
            pauses,
            ringer: ringing::Ringer::default(),
            held_calls: call_manner::HeldBack::default(),
            phone_calls_counted: BTreeSet::new(),
            writer,
            phone: phone::PhoneData::default(),
        }
    }

    fn ask(&self, service: &str, method: &'static str, args: Vec<Value>, tag: Tag) {
        if let Err(e) = bridge::gate(method, self.ctx.acting()) {
            log::debug!("inbox: {service}.{method} held back: {}", e.msg);
            return;
        }
        let (conn, tx) = (self.conn.clone(), self.tx.clone());
        let Some(bus) = self.bus_of(service) else {
            send_if_listening(
                &tx,
                Ev::Answer(tag, Err(BridgeError::ServiceMissing(service.to_string()))),
            );
            return;
        };
        self.ctx.spawn(async move {
            let answer = bridge::call_json(&conn, &bus, method, &args).await;
            if let Err(e) = &answer {
                log::info!("inbox: {method}: {e}");
            }
            send_if_listening(&tx, Ev::Answer(tag, answer));
        });
    }

    fn topic_names(&self) -> Vec<String> {
        self.views.keys().cloned().collect()
    }

    fn conversation_keys(&self) -> Vec<ChatKey> {
        self.conversations.keys().cloned().collect()
    }

    fn next_due(&self) -> Option<Instant> {
        let mut due: Vec<Instant> = self.recent_at.values().copied().collect();
        due.extend(self.views.values().filter_map(|v| v.reload_at));
        due.extend(self.conversations.values().filter_map(|c| c.pins_at));
        due.extend(self.conversations.values().filter_map(|c| c.viewing_at));
        due.extend(self.conversations.values().filter_map(|c| c.chat_again));
        due.extend(
            self.conversations
                .values()
                .filter_map(|c| c.model.about.next_lapse()),
        );
        due.extend(self.status_at);
        due.extend(self.typing_due());
        due.extend(self.pending.next_due());
        due.extend(self.pending.workspaces.next_due());
        due.extend(self.watching.next_due());
        due.extend(self.own.next_due());
        due.extend(self.pauses.next_due());
        due.into_iter().min()
    }

    fn tick(&mut self) {
        let now = Instant::now();
        self.ask_recent_due(now);
        self.accounts_tick(now);
        self.ask_missing_workspaces(now);
        self.take_typing_back(now);
        self.tell_watches_due(now);
        self.expire_due(now);
        self.me_tick(now);
        self.renew_pauses_due(now);
        let due: Vec<String> = self
            .views
            .iter()
            .filter(|(_, v)| v.reload_at.is_some_and(|at| at <= now))
            .map(|(t, _)| t.clone())
            .collect();
        for topic in due {
            self.load(&topic);
        }
        self.tick_conversations(now);
        if self.status_at.is_some_and(|at| at <= now) {
            self.status_at = Some(now + services::STATUS_TICK);
            self.publish_status();
        }
    }

    fn follow_region(&mut self) {
        self.tz = machine_zone(&self.ctx.hub);
        for conversation in self.conversations.values_mut() {
            conversation.model.follow_zone(&self.tz);
            conversation.model.about.write_last_seen(now_s(), &self.tz);
        }
        self.publish_status();
        self.publish_every_me();
        self.new_day();
    }

    fn new_day(&self) {
        for topic in self.topic_names() {
            self.publish_view(&topic);
        }
        for key in self.conversation_keys() {
            self.publish_conversation(&key);
        }
        self.publish_phone_calls();
    }

    fn window_shown_changed(&mut self, shown: bool) {
        if shown == self.window_shown {
            return;
        }
        self.window_shown = shown;
        self.phone_window_shown(shown);
        if !shown {
            self.status_at = None;
            return;
        }
        self.ask_workspaces_on_show();
        for name in self.status_services() {
            self.load_status(&name);
        }
        self.status_at = Some(Instant::now() + services::STATUS_TICK);
    }

    fn connected_names(&self) -> BTreeSet<String> {
        self.daemons
            .values()
            .filter(|d| d.service.has_chats() && d.service.state() == chats::CONNECTED)
            .map(|d| d.service.name.clone())
            .collect()
    }
}
