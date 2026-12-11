use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::process;
use std::thread::{self, JoinHandle};

use mars_core_proto::Role;

use super::*;

struct FakeCore {
    lines: BufReader<UnixStream>,
}

impl FakeCore {
    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.lines.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn write(&mut self, message: &Value) {
        writeln!(self.lines.get_mut(), "{message}").unwrap();
    }

    fn wait_for_hang_up(mut self) {
        let mut line = String::new();
        while self.lines.read_line(&mut line).is_ok_and(|read| read > 0) {}
    }
}

struct Rig {
    asker: CoreAsker<UnixStream>,
    gpg_agent: Option<UnixStream>,
    core: JoinHandle<()>,
}

fn rig(name: &str, script: impl FnOnce(FakeCore) + Send + 'static) -> Rig {
    let socket = env::temp_dir().join(format!("mars-pinentry-{}-{name}.sock", process::id()));
    fs::remove_file(&socket).ok();
    let listener = UnixListener::bind(&socket).unwrap();
    let core = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut core = FakeCore {
            lines: BufReader::new(stream),
        };
        assert_eq!(core.read()["role"], "ctl");
        core.write(&json!({
            "t": "welcome", "proto": 1, "build": "", "session": "", "profile": "", "topics": [],
        }));
        script(core);
    });
    let client = Client::connect(&socket, Role::Ctl).unwrap();
    fs::remove_file(&socket).unwrap();
    let (caller, gpg_agent) = UnixStream::pair().unwrap();
    Rig {
        asker: CoreAsker::new(client, caller),
        gpg_agent: Some(gpg_agent),
        core,
    }
}

fn question(kind: Kind, timeout: Option<Duration>) -> Question<'static> {
    Question {
        kind,
        description: Some("Unlock the key"),
        prompt: None,
        error: None,
        ok: None,
        cancel: None,
        new: false,
        refusable: false,
        pid: Some(7),
        timeout,
    }
}

impl Rig {
    fn ask(&mut self, kind: Kind, timeout: Option<Duration>) -> Result<String, Unanswered> {
        let answer = self.asker.ask(&question(kind, timeout));
        answer.map(|Answer(text)| text)
    }

    fn finish(self) {
        drop(self.asker);
        self.core.join().unwrap();
    }
}

#[test]
fn answers_come_back_past_messages_meant_for_nobody() {
    let mut rig = rig("answers", |mut core| {
        let ask = core.read();
        assert_eq!(ask["do"], "pinentry.ask");
        assert_eq!(ask["args"]["description"], "Unlock the key");
        core.write(&json!({"t": "ok", "id": "another", "data": {"text": "not this"}}));
        core.write(&json!({"t": "ok", "id": ask["id"], "data": {"text": "secret"}}));
        let ask = core.read();
        core.write(&json!({"t": "ok", "id": ask["id"], "data": {}}));
        let ask = core.read();
        core.write(&json!({"t": "err", "id": ask["id"], "code": "canceled", "msg": ""}));
    });
    assert_eq!(rig.ask(Kind::Passphrase, None), Ok("secret".to_owned()));
    assert_eq!(rig.ask(Kind::Confirm, None), Ok(String::new()));
    assert_eq!(rig.ask(Kind::Passphrase, None), Err(Unanswered::Dismissed));
    rig.finish();
}

#[test]
fn a_core_that_closes_mid_question_leaves_it_unavailable() {
    let mut rig = rig("closes", |mut core| {
        core.read();
    });
    assert_eq!(
        rig.ask(Kind::Passphrase, None),
        Err(Unanswered::Unavailable)
    );
    rig.finish();
}

#[test]
fn gpg_agent_hanging_up_ends_the_question() {
    let mut rig = rig("hang-up", FakeCore::wait_for_hang_up);
    drop(rig.gpg_agent.take());
    assert_eq!(rig.ask(Kind::Passphrase, None), Err(Unanswered::CallerGone));
    rig.finish();
}

#[test]
fn a_timed_out_question_closes_the_session_and_the_next_opens_one() {
    let mut rig = rig("times-out", |mut core| {
        assert_eq!(core.read()["do"], "pinentry.ask");
        assert_eq!(core.read()["do"], "pinentry.done");
        let begin = core.read();
        assert_eq!(begin["do"], "pinentry.begin");
        assert_eq!(begin["args"]["pid"], 7);
        let ask = core.read();
        core.write(&json!({"t": "ok", "id": ask["id"], "data": {"text": "late"}}));
    });
    let moment = Some(Duration::from_millis(20));
    assert_eq!(rig.ask(Kind::Passphrase, moment), Err(Unanswered::TimedOut));
    assert_eq!(rig.ask(Kind::Passphrase, None), Ok("late".to_owned()));
    rig.finish();
}
