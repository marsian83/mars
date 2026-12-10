use std::collections::HashMap;
use std::thread;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError, Reply};
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::notify::Quieters;
use crate::modules::notify::note::Note;

const HANG_TIMEOUT: Duration = Duration::from_millis(300);
const DEFAULT_WAIT: Duration = Duration::from_millis(100);
const DEFAULT_FLOOD_COUNT: u64 = 10;
const DEFAULT_FLOOD_BYTES: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptReply {
    Answer,
    Cancel,
}

pub(super) struct Test {
    id: &'static str,
    quieters: Quieters,
}

impl Test {
    #[must_use]
    pub(super) fn new(id: &'static str, quieters: Quieters) -> Test {
        Test { id, quieters }
    }
}

impl Module for Test {
    fn id(&self) -> &'static str {
        self.id
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        let id = self.id;
        vec![
            (format!("{id}.state"), Kind::State),
            (format!("{id}.list"), Kind::List),
            (format!("{id}.stream"), Kind::Stream),
            (format!("{id}.events"), Kind::Events),
            (format!("{id}.echo/*"), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        let hangs = verb
            .split_once('.')
            .is_some_and(|(_, short)| short == "hang");
        Some(if hangs {
            HANG_TIMEOUT
        } else {
            DEFAULT_COMMAND_TIMEOUT
        })
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        Some(format!(
            "{verb}/{}",
            args.get("target").and_then(Value::as_str).unwrap_or("")
        ))
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let quieters = self.quieters.clone();
        Box::pin(async move {
            quieters.register(
                ctx.id,
                Box::new(|note: &Note| {
                    if note.summary.contains("[quiet]") {
                        Some(true)
                    } else if note.summary.contains("[maybe]") {
                        None
                    } else {
                        Some(false)
                    }
                }),
            );
            let mut me = State::default();
            loop {
                let cmd = ctx.cmd().await;
                me.handle(&ctx, cmd).await;
            }
        })
    }
}

#[derive(Default)]
struct State {
    seen: u64,
    last: HashMap<String, Value>,
    failed: HashMap<String, u64>,
    hung: Vec<Reply>,
    opened: Vec<String>,
    closed: Vec<String>,
}

impl State {
    async fn handle(&mut self, ctx: &Ctx, cmd: Cmd) {
        let args = &cmd.args;
        match cmd.verb.as_str() {
            "topic.open" => {
                let topic = args["topic"].as_str().unwrap_or_default().to_string();
                ctx.state(&topic, json!({"args": args["args"]}));
                self.opened.push(topic);
                return;
            }
            "topic.close" => {
                self.closed
                    .push(args["topic"].as_str().unwrap_or_default().to_string());
                return;
            }
            _ => {}
        }
        if publish(ctx, cmd.short(), args) {
            return cmd.reply.ok(json!({}));
        }
        if cmd.short() == "hang" {
            self.hung.push(cmd.reply);
            return;
        }
        let answer = self.answer(ctx, &cmd).await;
        cmd.reply.send(answer);
    }

    async fn answer(&mut self, ctx: &Ctx, cmd: &Cmd) -> Result<Value, CmdError> {
        let id = ctx.id;
        let args = &cmd.args;
        match cmd.short() {
            "count" => {
                self.seen += 1;
                let target = args
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                self.last
                    .insert(target, args.get("n").cloned().unwrap_or(Value::Null));
                Ok(json!({}))
            }
            "get" => Ok(
                json!({"seen": self.seen, "last": self.last, "opened": self.opened, "closed": self.closed}),
            ),
            "release" => {
                for reply in self.hung.drain(..) {
                    reply.ok(json!({"late": true}));
                }
                Ok(json!({}))
            }
            "sleep" => {
                tokio::time::sleep(wait_arg(args)).await;
                Ok(json!({}))
            }
            "block" => {
                thread::sleep(wait_arg(args));
                Ok(json!({}))
            }
            "panic" => panic!("{id} was asked to panic"),
            "flood" => {
                flood(ctx, args);
                Ok(json!({}))
            }
            "prompt" => {
                let fields = json!({"message": args.get("message").cloned().unwrap_or(json!("Say the word"))});
                let pid = ctx.hub.prompt_add(id, "test", &fields);
                Ok(json!({"id": pid}))
            }
            "answer" => Ok(self.prompt_reply(ctx, args, PromptReply::Answer)),
            "cancel" => Ok(self.prompt_reply(ctx, args, PromptReply::Cancel)),
            "act" => ctx.acting().map(|()| json!({})),
            _ => Err(CmdError::unknown(format!("no command {}", cmd.verb))),
        }
    }

    fn prompt_reply(&mut self, ctx: &Ctx, args: &Value, reply: PromptReply) -> Value {
        let pid = args
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if reply == PromptReply::Cancel || args.get("text").and_then(Value::as_str) == Some("right")
        {
            ctx.hub.prompt_remove(&pid);
            self.failed.remove(&pid);
            return json!({"accepted": true});
        }
        let failed = self.failed.entry(pid.clone()).or_default();
        *failed += 1;
        ctx.hub.prompt_update(
            &pid,
            &json!({"phase": "asking", "error": "Incorrect password, try again", "failed": *failed}),
        );
        json!({"accepted": false})
    }
}

fn publish(ctx: &Ctx, short: &str, args: &Value) -> bool {
    let topic = |kind: &str| format!("{}.{kind}", ctx.id);
    match short {
        "state" => ctx.state(
            &topic("state"),
            args.get("value").cloned().unwrap_or(json!({})),
        ),
        "patch" => ctx
            .hub
            .merge_state(&topic("state"), args.get("patch").unwrap_or(&json!({}))),
        "list" => {
            let rows = args
                .get("rows")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            ctx.list(&topic("list"), rows);
        }
        "rows" => ctx.list(&topic("list"), made_rows(args)),
        "stream" => ctx.val(
            &topic("stream"),
            args.get("value").cloned().unwrap_or(Value::Null),
        ),
        "event" => ctx.event(
            &topic("events"),
            &topic("events"),
            args.get("data").cloned().unwrap_or(Value::Null),
        ),
        _ => return false,
    }
    true
}

fn made_rows(args: &Value) -> Vec<Value> {
    let number = |key: &str| args.get(key).and_then(Value::as_u64).unwrap_or(0);
    let filler = "x".repeat(usize::try_from(number("size")).unwrap_or(0));
    let first = number("from");
    (first..first + number("n"))
        .map(|i| json!({"id": format!("r{i}"), "blob": filler}))
        .collect()
}

fn flood(ctx: &Ctx, args: &Value) {
    let id = ctx.id;
    let count = args
        .get("n")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_FLOOD_COUNT);
    let size = args
        .get("size")
        .and_then(Value::as_u64)
        .and_then(|size| usize::try_from(size).ok())
        .unwrap_or(DEFAULT_FLOOD_BYTES);
    let what = args.get("what").and_then(Value::as_str).unwrap_or("state");
    for i in 0..count {
        let blob = format!("{i}{}", "x".repeat(size));
        match what {
            "list" => ctx.list(
                &format!("{id}.list"),
                vec![json!({"id": "big", "i": i, "blob": blob})],
            ),
            "events" => ctx.event(
                &format!("{id}.events"),
                &format!("{id}.events"),
                json!({"i": i, "blob": blob}),
            ),
            "stream" => ctx.val(&format!("{id}.stream"), json!({"i": i})),
            _ => ctx.state(&format!("{id}.state"), json!({"i": i, "blob": blob})),
        }
    }
}

fn wait_arg(args: &Value) -> Duration {
    args.get("ms")
        .and_then(Value::as_u64)
        .map_or(DEFAULT_WAIT, Duration::from_millis)
}
