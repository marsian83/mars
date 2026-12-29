use std::collections::HashMap;
use std::env;
use std::fs;
use std::mem;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_ext::wire::FromExtension;
use mars_ext::wire::ToExtension;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::net::unix::OwnedReadHalf;
use tokio::net::unix::OwnedWriteHalf;
use tokio::time;
use tokio::time::Instant;

const WAIT: Duration = Duration::from_secs(5);

#[must_use]
pub fn places(name: &str) -> Places {
    let dir = env::temp_dir().join(format!("mars-ext-claude-{name}-{}", process::id()));
    fs::remove_dir_all(&dir).ok();
    places_in(&dir)
}

#[must_use]
pub fn places_in(dir: &Path) -> Places {
    let places = Places {
        claude_config: dir.join("claude"),
        claude_json: dir.join("claude.json"),
        remote_folders: dir.join("remote-folders.json"),
        home: PathBuf::from("/home/someone"),
        state: dir.join("state"),
        runtime: dir.join("run"),
        data_dirs: Vec::new(),
        program_dirs: Vec::new(),
    };
    fs::create_dir_all(places.claude_config.join("sessions")).unwrap();
    fs::create_dir_all(&places.runtime).unwrap();
    places
}

pub async fn served<F: Future<Output = ()>>(places: &Places, script: impl FnOnce(FakeCore) -> F) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let (core, events) = mars_ext::connect(ours);
    let ((), served) = tokio::join!(
        script(FakeCore::on(theirs)),
        mars_ext_claude::serve(core, events, places)
    );
    served.unwrap();
}

#[must_use]
pub fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}

#[must_use]
pub fn proc_start(pid: u32) -> String {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    stat.rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_string()
}

pub struct Asked {
    pub op: String,
    pub args: Value,
}

pub struct FakeCore {
    heard: BufReader<OwnedReadHalf>,
    say: OwnedWriteHalf,
    pending: Vec<u8>,
    published: HashMap<String, Value>,
    pub asked: Vec<Asked>,
    next_id: u64,
    last_hold: u64,
    pub hold_back_inhibit: bool,
    held_back: Vec<(u64, Value)>,
}

type Answer = (u64, Result<Value, String>);

impl FakeCore {
    #[must_use]
    pub fn on(stream: UnixStream) -> FakeCore {
        let (heard, say) = stream.into_split();
        FakeCore {
            heard: BufReader::new(heard),
            say,
            pending: Vec::new(),
            published: HashMap::new(),
            asked: Vec::new(),
            next_id: 1,
            last_hold: 0,
            hold_back_inhibit: false,
            held_back: Vec::new(),
        }
    }

    pub async fn connected(&mut self, clients: Value) {
        self.tell(&ToExtension::Tell {
            body: json!({"shown": []}),
        })
        .await;
        for (topic, value) in [
            ("hypr.clients", clients),
            ("hypr.active", Value::Null),
            ("arrangement.lid", Value::Null),
            ("session", Value::Null),
        ] {
            self.topic(topic, value).await;
        }
    }

    pub async fn shown(&mut self, surfaces: &[&str]) {
        self.tell(&ToExtension::Tell {
            body: json!({ "shown": surfaces }),
        })
        .await;
    }

    pub async fn topic(&mut self, topic: &str, value: Value) {
        self.tell(&ToExtension::Topic {
            topic: topic.into(),
            value,
        })
        .await;
    }

    async fn tell(&mut self, message: &ToExtension) {
        self.say.write_all(&message.encode()).await.unwrap();
    }

    async fn hear(&mut self) -> Option<Answer> {
        let read = self
            .heard
            .read_until(b'\n', &mut self.pending)
            .await
            .unwrap();
        assert!(read > 0, "the extension hung up");
        let line = mem::take(&mut self.pending);
        match FromExtension::decode(&line).unwrap() {
            FromExtension::Publish { topic, value } => {
                self.published.insert(topic, value);
                None
            }
            FromExtension::Call { id, op, args } => {
                let body = if op == "power.inhibit" {
                    let id = args["id"].as_u64().unwrap_or_else(|| {
                        self.last_hold += 1;
                        self.last_hold
                    });
                    json!({ "id": id })
                } else {
                    json!({})
                };
                let held = self.hold_back_inhibit && op == "power.inhibit";
                self.asked.push(Asked { op, args });
                if held {
                    self.held_back.push((id, body));
                } else {
                    self.tell(&ToExtension::Done { id, body }).await;
                }
                None
            }
            FromExtension::Done { id, body } => Some((id, Ok(body))),
            FromExtension::Failed { id, code, .. } => Some((id, Err(code))),
            FromExtension::Note { .. } => None,
        }
    }

    pub async fn call(&mut self, op: &str, args: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.tell(&ToExtension::Call {
            id,
            op: op.into(),
            args,
        })
        .await;
        self.answer_to(id, op).await
    }

    pub async fn hook(&mut self, hook: &str, event: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.tell(&ToExtension::Hook {
            id,
            hook: hook.into(),
            event,
        })
        .await;
        self.answer_to(id, hook).await.unwrap()
    }

    pub async fn let_held_back_go(&mut self) {
        for (id, body) in mem::take(&mut self.held_back) {
            self.tell(&ToExtension::Done { id, body }).await;
        }
    }

    async fn answer_to(&mut self, id: u64, what: &str) -> Result<Value, String> {
        let answered = async {
            loop {
                if let Some((heard_id, result)) = self.hear().await
                    && heard_id == id
                {
                    return result;
                }
            }
        };
        time::timeout(WAIT, answered)
            .await
            .unwrap_or_else(|_| panic!("{what} was answered"))
    }

    pub async fn until(&mut self, what: &str, holds: impl Fn(&FakeCore) -> bool) {
        let heard_enough = async {
            while !holds(self) {
                self.hear().await;
            }
        };
        time::timeout(WAIT, heard_enough)
            .await
            .unwrap_or_else(|_| panic!("waited for {what}"));
    }

    pub async fn heard_for(&mut self, how_long: Duration) {
        let until = Instant::now() + how_long;
        while time::timeout_at(until, self.hear()).await.is_ok() {}
    }

    #[must_use]
    pub fn published(&self, topic: &str) -> Option<&Value> {
        self.published.get(topic)
    }

    #[must_use]
    pub fn row(&self, id: &str) -> Option<&Value> {
        self.rows().iter().find(|row| row["id"] == id)
    }

    #[must_use]
    pub fn rows(&self) -> &[Value] {
        self.published
            .get("sessions")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn asked_for(&self, op: &str) -> Vec<&Value> {
        self.asked
            .iter()
            .filter(|asked| asked.op == op)
            .map(|asked| &asked.args)
            .collect()
    }

    #[must_use]
    pub fn focused(&self) -> Vec<&str> {
        self.asked
            .iter()
            .filter(|asked| asked.op == "hypr.focus_window")
            .filter_map(|asked| asked.args["address"].as_str())
            .collect()
    }
}
