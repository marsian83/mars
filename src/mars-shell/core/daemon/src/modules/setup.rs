use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::{now_s, py, sleep_until};

const DONE: Duration = Duration::from_millis(1300);
const TICK: Duration = Duration::from_secs(1);
const SAME_RUN_WITHIN_S: f64 = 0.5;
const TITLE: &str = "Refreshing your setup";
const COMPLETE_SOUND: &str = "complete";

pub struct Setup;

impl Module for Setup {
    fn id(&self) -> &'static str {
        "setup"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("setup".into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut sheet = Sheet::new(now_s());
            ctx.state("setup", sheet.json());
            let mut hide_at: Option<Instant> = None;
            loop {
                let tick_at = sheet.ticking().then(|| Instant::now() + TICK);
                tokio::select! {
                    () = sleep_until(tick_at) => sheet.tick(now_s()),
                    () = sleep_until(hide_at) => {
                        hide_at = None;
                        sheet.up = false;
                    }
                    cmd = ctx.cmd() => {
                        if let Some(at) = command(&ctx, &mut sheet, cmd) {
                            hide_at = Some(at);
                        }
                        if !sheet.hides_itself() {
                            hide_at = None;
                        }
                    }
                }
                ctx.state("setup", sheet.json());
            }
        })
    }
}

fn command(ctx: &Ctx, sheet: &mut Sheet, cmd: Cmd) -> Option<Instant> {
    use serde::Deserialize;

    let mut hide_at = None;
    let answer = match cmd.verb.as_str() {
        "setup.front" => {
            let words: Vec<String> =
                Deserialize::deserialize(&cmd.args["words"]).unwrap_or_default();
            let outs = sheet.message(&words, now_s());
            let completed = outs.contains(&Out::Completed);
            for out in outs {
                match out {
                    Out::HideSoon => hide_at = Some(Instant::now() + DONE),
                    Out::Notify { summary, body } => {
                        ctx.hub.tell(
                            "notify",
                            "notify.post",
                            json!({"app": "Setup", "summary": summary, "body": body, "transient": true,
                                   "suppress_sound": completed}),
                        );
                    }
                    Out::Completed => {
                        ctx.hub
                            .tell("sounds", "sounds.play", json!({"event": COMPLETE_SOUND}));
                    }
                }
            }
            Ok(json!({}))
        }
        "setup.open" => {
            sheet.open();
            Ok(json!({}))
        }
        "setup.dismiss" => {
            sheet.dismiss();
            Ok(json!({}))
        }
        other => Err(CmdError::unknown(format!("no command {other}"))),
    };
    cmd.reply.send(answer);
    hide_at
}

#[derive(Debug, PartialEq)]
enum Out {
    HideSoon,
    Notify { summary: String, body: String },
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunState {
    Idle,
    Running,
    Paused,
    Done,
    Problems,
}

impl RunState {
    #[must_use]
    fn as_str(self) -> &'static str {
        match self {
            RunState::Idle => "idle",
            RunState::Running => "running",
            RunState::Paused => "paused",
            RunState::Done => "done",
            RunState::Problems => "problems",
        }
    }
}

#[derive(Clone, Debug)]
struct Sheet {
    pub state: RunState,
    pub started: f64,
    pub dismissed: bool,
    pub title: String,
    pub text: String,
    pub clock: String,
    pub up: bool,
}

impl Sheet {
    #[must_use]
    fn new(now: f64) -> Sheet {
        Sheet {
            state: RunState::Idle,
            started: now,
            dismissed: false,
            title: TITLE.into(),
            text: String::new(),
            clock: String::new(),
            up: false,
        }
    }

    #[must_use]
    fn json(&self) -> Value {
        json!({
            "state": self.state.as_str(), "title": self.title, "text": self.text, "clock": self.clock,
            "started": if self.started.is_finite() { Value::from(self.started) } else { Value::Null },
            "dismissed": self.dismissed, "sheet": self.up,
        })
    }

    #[must_use]
    fn ticking(&self) -> bool {
        self.state == RunState::Running && self.up
    }

    #[must_use]
    fn hides_itself(&self) -> bool {
        self.up && self.state == RunState::Done
    }

    fn tick(&mut self, now: f64) {
        if self.state == RunState::Running {
            self.clock = self.elapsed(now);
        }
    }

    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Python's int() of the elapsed seconds; a finite difference of two times fits i64"
    )]
    fn elapsed(&self, now: f64) -> String {
        let elapsed = now - self.started;
        let seconds = if elapsed.is_finite() {
            (elapsed.trunc() as i64).max(0)
        } else {
            0
        };
        if seconds >= 60 {
            format!("{}m {:02}s", seconds / 60, seconds % 60)
        } else {
            format!("{seconds}s")
        }
    }

    fn open(&mut self) {
        self.dismissed = false;
        self.up = true;
    }

    fn message(&mut self, words: &[String], now: f64) -> Vec<Out> {
        if words.len() < 2 {
            return Vec::new();
        }
        let Some(started) = py::float(&words[1]) else {
            return Vec::new();
        };
        let text = words[2..].join(" ");
        if (started - self.started).abs() > SAME_RUN_WITHIN_S {
            self.started = started;
            self.dismissed = false;
            self.state = RunState::Idle;
        }
        match words[0].as_str() {
            "step" => {
                self.running(&text, now);
                Vec::new()
            }
            "pause" => {
                self.state = RunState::Paused;
                self.up = false;
                Vec::new()
            }
            "done" => self.finish(RunState::Done, now),
            "problems" => self.finish(RunState::Problems, now),
            _ => Vec::new(),
        }
    }

    fn running(&mut self, text: &str, now: f64) {
        if !matches!(self.state, RunState::Running | RunState::Paused) {
            self.title = TITLE.into();
        }
        self.state = RunState::Running;
        self.text = text.into();
        self.tick(now);
        if !self.dismissed {
            self.up = true;
        }
    }

    fn finish(&mut self, outcome: RunState, now: f64) -> Vec<Out> {
        let ok = outcome == RunState::Done;
        self.state = outcome;
        let took = self.elapsed(now);
        let mut outs = if ok { vec![Out::Completed] } else { Vec::new() };
        if self.dismissed {
            let (summary, body) = if ok {
                ("Setup applied".to_string(), format!("Took {took}"))
            } else {
                (
                    "Setup applied, with problems".to_string(),
                    format!("Their notifications say what went wrong · {took}"),
                )
            };
            outs.push(Out::Notify { summary, body });
            return outs;
        }
        self.title = if ok {
            "All set"
        } else {
            "Finished with problems"
        }
        .into();
        self.text = if ok {
            format!("Took {took}")
        } else {
            "Their notifications say what went wrong".into()
        };
        self.clock = if ok { String::new() } else { took };
        self.up = true;
        if ok {
            outs.push(Out::HideSoon);
        }
        outs
    }

    fn dismiss(&mut self) {
        if self.state == RunState::Running {
            self.dismissed = true;
        }
        self.up = false;
    }
}

#[cfg(test)]
mod goldens {
    use super::*;

    const GOLDENS: &str = include_str!("../../../goldens/setup.jsonl");

    struct Replay {
        sheet: Sheet,
        hide_pending: bool,
        now: f64,
    }

    impl Replay {
        fn new(now: f64) -> Replay {
            Replay {
                sheet: Sheet::new(now),
                hide_pending: false,
                now,
            }
        }

        fn event(&mut self, event: &[Value]) -> Vec<Value> {
            let word = |i: usize| event[i].as_str().unwrap_or_default().to_string();
            let mut notes = Vec::new();
            match word(0).as_str() {
                "msg" => {
                    let words: Vec<String> = event[1..]
                        .iter()
                        .map(|word| word.as_str().unwrap().to_string())
                        .collect();
                    for out in self.sheet.message(&words, self.now) {
                        match out {
                            Out::HideSoon => self.hide_pending = true,
                            Out::Notify { summary, body } => notes.push(json!([summary, body])),
                            Out::Completed => {}
                        }
                    }
                }
                "open" => self.sheet.open(),
                "key" if self.sheet.up => self.key(&word(1)),
                "wait" => self.wait(event[1].as_f64().unwrap()),
                "fire" if self.hide_pending => {
                    self.hide_pending = false;
                    self.sheet.up = false;
                }
                _ => {}
            }
            if !self.sheet.hides_itself() {
                self.hide_pending = false;
            }
            notes
        }

        fn key(&mut self, name: &str) {
            let ended = matches!(self.sheet.state, RunState::Done | RunState::Problems);
            match name {
                "Escape" => self.sheet.dismiss(),
                "Return" | "KP_Enter" | "space" if ended => self.sheet.dismiss(),
                _ => {}
            }
        }

        fn wait(&mut self, seconds: f64) {
            let mut waited = 0.0;
            while waited + 1.0 <= seconds {
                waited += 1.0;
                self.now += 1.0;
                if self.sheet.ticking() {
                    self.sheet.tick(self.now);
                }
            }
            self.now += seconds - waited;
        }
    }

    #[test]
    #[expect(
        clippy::float_cmp,
        reason = "the replayed clock adds the same steps the recorder added"
    )]
    fn runs_of_setup_sh() {
        let mut replay = Replay::new(0.0);
        let mut n = 0;
        for line in GOLDENS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let mut notes = Vec::new();
            if case.get("run").is_some() {
                replay = Replay::new(case["now"].as_f64().unwrap());
            } else {
                notes = replay.event(case["event"].as_array().unwrap());
                assert_eq!(replay.now, case["now"].as_f64().unwrap());
            }
            let viewed = replay.sheet.json();
            let got = json!({"state": viewed["state"], "title": viewed["title"], "text": viewed["text"], "clock": viewed["clock"],
                             "dismissed": viewed["dismissed"], "shown": viewed["sheet"], "started": viewed["started"]});
            assert_eq!(got, case["after"], "{case}");
            if case.get("notes").is_some() {
                assert_eq!(Value::from(notes), case["notes"], "{case}");
            }
            n += 1;
        }
        assert!(n > 700, "{n}");
    }

    #[test]
    fn a_step_right_after_the_end_keeps_the_sheet_up() {
        let mut replay = Replay::new(0.0);
        for event in [
            json!(["msg", "done", "1"]),
            json!(["msg", "step", "1", "Checking"]),
            json!(["fire"]),
        ] {
            replay.event(event.as_array().unwrap());
        }
        assert!(replay.sheet.up);
    }
}
