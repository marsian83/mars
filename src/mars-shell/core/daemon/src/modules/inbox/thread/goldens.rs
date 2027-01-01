use std::collections::HashMap;
use std::time::Instant;

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::super::look::{int, text};
use super::{Call, Msg, PAGE, Thread};

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_thread.jsonl");
const NOW: i64 = 1_794_729_600;
const CHAT: &str = "chat@demo";

struct Daemon {
    history: Vec<Msg>,
    media: HashMap<String, (u64, u64)>,
}

impl Daemon {
    fn messages(&self, before: i64) -> Vec<Msg> {
        let top = if before > 0 { before } else { i64::MAX };
        let mut h: Vec<&Msg> = self
            .history
            .iter()
            .filter(|m| int(m.get("ts")) <= top)
            .collect();
        h.sort_by(|a, b| (int(a.get("ts")), text(a, "id")).cmp(&(int(b.get("ts")), text(b, "id"))));
        let from = h.len().saturating_sub(PAGE as usize);
        h[from..].iter().map(|m| (*m).clone()).collect()
    }
}

fn run(t: &mut Thread, d: &mut Daemon) -> Vec<Value> {
    let mut said = Vec::new();
    while !t.calls.is_empty() {
        let calls: Vec<Call> = t.calls.drain(..).collect();
        let mut after = Vec::new();
        for c in calls {
            match c {
                Call::Messages {
                    serial,
                    before,
                    kind,
                } => {
                    said.push(json!(["ListMessages", CHAT, before, PAGE]));
                    let rows = d.messages(before);
                    t.page(serial, rows, kind);
                    said.extend(run(t, d));
                }
                Call::Pins { .. } => after.push(json!(["Pins", CHAT])),
                Call::Viewing(true) => after.push(json!(["Viewing", CHAT])),
                Call::Viewing(false) => said.push(json!(["Viewing", ""])),
                Call::MoreHistory => said.push(json!(["MoreHistory", CHAT])),
                Call::MarkRead => said.push(json!(["MarkRead", CHAT])),
                Call::MapTiles { .. } => {}
                Call::Around { .. } => unreachable!("no scenario jumps"),
                Call::Media { id, made, serial } => {
                    said.push(json!(["Media", CHAT, id]));
                    d.media.insert(id, (made, serial));
                }
            }
        }
        said.extend(after);
    }
    said
}

fn msg(v: &Value) -> Msg {
    v.as_object().unwrap().clone()
}

struct Scenario {
    thread: Option<Thread>,
    daemon: Daemon,
    held: Vec<Msg>,
    clock: Instant,
    tz: TimeZone,
}

impl Scenario {
    fn opened(&mut self, op: &[Value]) -> Vec<Value> {
        self.daemon.history = op[2].as_array().unwrap().iter().map(msg).collect();
        self.held = op[3].as_array().unwrap().iter().map(msg).collect();
        let mut thread = Thread::new(msg(&op[1]), self.tz.clone());
        thread.open();
        let said = run(&mut thread, &mut self.daemon);
        self.thread = Some(thread);
        said
    }

    fn history_came(&mut self, chat: &str) {
        if !self.held.is_empty() {
            let mut history = std::mem::take(&mut self.held);
            history.append(&mut self.daemon.history);
            self.daemon.history = history;
        }
        let t = self.thread.as_mut().unwrap();
        let had = t.has_messages();
        if t.history(chat) && had {
            t.older();
        }
    }

    fn signal(&mut self, what: &str, op: &[Value]) -> Vec<Value> {
        if what == "history" {
            self.history_came(op[1].as_str().unwrap());
        }
        let t = self.thread.as_mut().unwrap();
        let arg = |i: usize| op[i].as_str().unwrap();
        match what {
            "message" => {
                let m = msg(&op[1]);
                if !self.daemon.history.iter().any(|h| h["id"] == m["id"]) {
                    self.daemon.history.push(m.clone());
                }
                t.message(m);
            }
            "deleted" => t.deleted(arg(1)),
            "status" => t.status(arg(1), op[2].as_i64().unwrap()),
            "history" => {}
            "older" => {
                t.older();
            }
            "activity" => {
                let first = arg(1).split(' ').next().unwrap().to_lowercase();
                let activity = msg(&json!({
                    "person": format!("{first}@demo"), "name": arg(1), "what": arg(2)
                }));
                t.about.activity(&activity, self.clock);
            }
            "presence" => t.about.seen(
                op[1].as_bool().unwrap(),
                op[2].as_i64().unwrap(),
                NOW,
                &self.tz,
            ),
            "fetched" => {
                let (made, serial) = self.daemon.media.remove(arg(1)).unwrap();
                t.fetched(serial, arg(1), made, op[2].as_str().map(String::from));
            }
            other => panic!("{other}"),
        }
        run(t, &mut self.daemon)
    }
}

fn check_step(t: &Thread, step: &Value, items: &Value, said: Vec<Value>, ctx: &str) {
    assert_eq!(t.snapshot(NOW), *items, "{ctx}");
    assert_eq!(Value::Array(said), step["calls"], "{ctx}");
    assert_eq!(json!(t.more), step["more"], "{ctx}");
    assert_eq!(json!(t.loading()), step["loading"], "{ctx}");
    assert_eq!(json!(t.asked_phone), step["asked_phone"], "{ctx}");
    assert_eq!(json!(t.about.text()), step["about"], "{ctx}");
    assert_eq!(json!(t.fetching), step["fetching"], "{ctx}");
    assert_eq!(json!(t.to_fetch), step["to_fetch"], "{ctx}");
    assert_eq!(json!(int(t.chat.get("unread"))), step["unread"], "{ctx}");
}

fn check_end(t: &Thread, c: &Value, n: usize) {
    let fin = c["final"].as_object().unwrap();
    assert_eq!(fin.len(), t.bubbles.len(), "scenario {n}");
    for (id, m) in fin {
        assert_eq!(
            Value::Object(t.bubbles[id].msg.clone()),
            *m,
            "scenario {n}: {id}"
        );
    }
    assert_eq!(
        json!(t.first.as_ref().map(|m| text(m, "id"))),
        c["first"],
        "scenario {n}"
    );
    assert_eq!(
        json!(t.last.as_ref().map(|m| text(m, "id"))),
        c["last"],
        "scenario {n}"
    );
}

#[test]
fn threads_against_their_python() {
    let tz = TimeZone::get("Europe/Berlin").unwrap();
    let (mut scenarios, mut steps) = (0, 0);
    for (n, line) in GOLDENS.lines().enumerate() {
        let c: Value = serde_json::from_str(line).unwrap();
        if c.get("bubble").is_some() {
            continue;
        }
        let mut scenario = Scenario {
            thread: None,
            daemon: Daemon {
                history: Vec::new(),
                media: HashMap::new(),
            },
            held: Vec::new(),
            clock: Instant::now(),
            tz: tz.clone(),
        };
        let mut items = Value::Null;
        for step in c["steps"].as_array().unwrap() {
            let op = step["op"].as_array().unwrap();
            let what = op[0].as_str().unwrap();
            let said = if what == "open" {
                scenario.opened(op)
            } else {
                scenario.signal(what, op)
            };
            if !step["items"].is_null() {
                items = step["items"].clone();
            }
            let ctx = format!("scenario {n}, step {steps}: {}", step["op"]);
            check_step(scenario.thread.as_ref().unwrap(), step, &items, said, &ctx);
            steps += 1;
        }
        check_end(scenario.thread.as_ref().unwrap(), &c, n);
        scenarios += 1;
    }
    assert_eq!(scenarios, 63);
    assert!(steps > 800, "{steps}");
}
