use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mars_core_proto::Kind;
use rustix::process::{
    Pid, test_kill_current_process_group, test_kill_process, test_kill_process_group,
};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::{now_s, py, sleep_until};

const TICK: Duration = Duration::from_secs(1);
const DEFAULT_DIR: &str = "/tmp";

pub(super) struct Record;

impl Module for Record {
    fn id(&self) -> &'static str {
        "record"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("record".into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let dir = env::var_os("MARS_RECORD_DIR")
                .filter(|value| !value.is_empty())
                .map_or_else(|| PathBuf::from(DEFAULT_DIR), PathBuf::from);
            let mut since = read_since(&dir);
            ctx.state("record", view(since, now_s()));
            let mut tick = ticking(since).then(|| Instant::now() + TICK);
            loop {
                tokio::select! {
                    () = sleep_until(tick) => {
                        since = read_since(&dir);
                        ctx.state("record", view(since, now_s()));
                        tick = ticking(since).then(|| Instant::now() + TICK);
                    }
                    cmd = ctx.cmd() => match cmd.verb.as_str() {
                        "record.front" => {
                            since = read_since(&dir);
                            ctx.state("record", view(since, now_s()));
                            if !ticking(since) {
                                tick = None;
                            } else if tick.is_none() {
                                tick = Some(Instant::now() + TICK);
                            }
                        }
                        other => cmd.reply.err(CmdError::unknown(format!("no command {other}"))),
                    },
                }
            }
        })
    }
}

fn ticking(since: Option<f64>) -> bool {
    since.is_some_and(|start| start != 0.0)
}

#[must_use]
fn read_since(dir: &Path) -> Option<f64> {
    let first_word = |name: &str| -> Option<String> {
        let text = String::from_utf8(fs::read(dir.join(name)).ok()?).ok()?;
        py::split(&text).first().map(ToString::to_string)
    };
    let pid = py::int(&first_word("wf-recorder.pid")?)?;
    if !alive(pid) {
        return None;
    }
    py::float(&first_word("wf-recorder.start")?)
}

fn alive(pid: i64) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    match pid {
        0 | -1 => test_kill_current_process_group().is_ok() || pid == -1,
        process if process > 0 => {
            Pid::from_raw(process).is_some_and(|process| test_kill_process(process).is_ok())
        }
        group => group
            .checked_neg()
            .and_then(Pid::from_raw)
            .is_some_and(|group| test_kill_process_group(group).is_ok()),
    }
}

#[must_use]
fn view(since: Option<f64>, now: f64) -> Value {
    let elapsed = seconds(since, now);
    json!({
        "on": since.is_some(),
        "since": since.filter(|start| start.is_finite()),
        "seconds": elapsed,
        "beat": elapsed % 2 == 1,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Python's int() of the elapsed seconds; a finite difference of two times fits i64"
)]
fn seconds(since: Option<f64>, now: f64) -> i64 {
    match since {
        Some(start) if start != 0.0 => {
            let elapsed = now - start;
            if elapsed.is_finite() {
                (elapsed.trunc() as i64).max(0)
            } else {
                0
            }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod goldens {
    use std::process::Command;

    use super::*;

    const GOLDENS: &str = include_str!("../../../goldens/record.jsonl");

    fn shown(since: Option<f64>, now: f64) -> Value {
        let viewed = view(since, now);
        let on = viewed["on"] == true;
        json!({"on": on, "seconds": if on { viewed["seconds"].clone() } else { Value::Null }, "beat": on && viewed["beat"] == true, "ticking": ticking(since)})
    }

    #[test]
    fn pidfiles_and_the_pill() {
        let dir = env::temp_dir().join(format!("mars-core-record-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let _gone = RemovedOnDrop(dir.clone());
        let mut dead = Command::new("true").spawn().unwrap();
        dead.wait().unwrap();
        let (me, dead) = (std::process::id().to_string(), dead.id().to_string());
        let write = |name: &str, v: &Value| match v.as_str() {
            Some(t) => fs::write(
                dir.join(name),
                t.replace("self", &me).replace("dead", &dead),
            )
            .unwrap(),
            None => remove_if_present(&dir.join(name)),
        };
        let mut since = None;
        let mut n = 0;
        for line in GOLDENS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let now = case["now"].as_f64().unwrap();
            match case["run"].as_str() {
                None => {
                    write("wf-recorder.pid", &case["pid"]);
                    write("wf-recorder.start", &case["start"]);
                    since = read_since(&dir);
                    if case.get("raises").is_some() {
                        assert_eq!(since, None, "{case}");
                        n += 1;
                        continue;
                    }
                }
                Some("start") => {
                    write("wf-recorder.pid", &json!("self"));
                    write("wf-recorder.start", &json!("1794600000.1"));
                    since = read_since(&dir);
                }
                Some(what) => {
                    if what == "die" {
                        write("wf-recorder.pid", &json!("dead"));
                    }
                    if ticking(since) {
                        since = read_since(&dir);
                    }
                }
            }
            let mut want = case.clone();
            for k in ["pid", "start", "now", "run"] {
                want.as_object_mut().unwrap().remove(k);
            }
            let text = want.as_object_mut().unwrap().remove("text").unwrap();
            let seconds = text.as_str().map(|clock| {
                let (minutes, seconds) = clock.split_once(':').unwrap();
                minutes.parse::<i64>().unwrap() * 60 + seconds.parse::<i64>().unwrap()
            });
            want["seconds"] = json!(seconds);
            assert_eq!(shown(since, now), want, "{case}");
            n += 1;
        }
        assert_eq!(n, 846);
    }

    struct RemovedOnDrop(PathBuf);

    impl Drop for RemovedOnDrop {
        fn drop(&mut self) {
            if let Err(error) = fs::remove_dir_all(&self.0) {
                eprintln!("leaving {}: {error}", self.0.display());
            }
        }
    }

    fn remove_if_present(path: &Path) {
        if let Err(error) = fs::remove_file(path) {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
        }
    }
}
