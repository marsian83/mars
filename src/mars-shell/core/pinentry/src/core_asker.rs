use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, ToCore};
use rustix::event::{self, PollFd, PollFlags, Timespec};
use rustix::io::Errno;
use serde_json::{Value, json};

use crate::asking::{Answer, Asker, Kind, Question, Unanswered};

#[cfg(test)]
mod tests;

const CANCELED: &str = "canceled";
const REFUSED: &str = "denied";

pub(crate) struct CoreAsker<C> {
    client: Client,
    caller: C,
    session_open: bool,
    commands_sent: u64,
}

enum Woken {
    Core,
    CallerLeft,
    Deadline,
}

impl<C: AsFd> CoreAsker<C> {
    pub(crate) fn new(client: Client, caller: C) -> CoreAsker<C> {
        CoreAsker {
            client,
            caller,
            session_open: true,
            commands_sent: 0,
        }
    }

    fn send(&mut self, verb: &str, args: Value) -> io::Result<String> {
        self.commands_sent += 1;
        let id = format!("p{}", self.commands_sent);
        self.client.send(&ToCore::Cmd {
            id: Some(id.clone()),
            verb: verb.into(),
            args,
        })?;
        Ok(id)
    }

    fn send_question(&mut self, question: &Question<'_>) -> io::Result<String> {
        if !self.session_open {
            self.send("pinentry.begin", json!({ "pid": question.pid }))?;
            self.session_open = true;
        }
        self.send("pinentry.ask", question.to_args())
    }

    fn close_session(&mut self) {
        self.session_open = false;
        self.send("pinentry.done", json!({})).ok();
    }

    fn reply_so_far(
        &mut self,
        id: &str,
        kind: Kind,
    ) -> io::Result<Option<Result<Answer, Unanswered>>> {
        while let Some(msg) = self.client.recv_timeout(Duration::ZERO)? {
            match msg {
                FromCore::Ok { id: got, data } if got == id => {
                    return Ok(Some(answer(kind, &data)));
                }
                FromCore::Err {
                    id: Some(got),
                    code,
                    ..
                } if got == id => {
                    return Ok(Some(Err(match code.as_ref() {
                        CANCELED => Unanswered::Dismissed,
                        REFUSED => Unanswered::Refused,
                        _ => Unanswered::Unavailable,
                    })));
                }
                FromCore::Bye { .. } => return Err(io::ErrorKind::ConnectionAborted.into()),
                _ => {}
            }
        }
        Ok(None)
    }
}

impl<C: AsFd> Asker for CoreAsker<C> {
    fn ask(&mut self, question: &Question<'_>) -> Result<Answer, Unanswered> {
        let deadline = question.timeout.map(|timeout| Instant::now() + timeout);
        let id = self
            .send_question(question)
            .map_err(|_| Unanswered::Unavailable)?;
        loop {
            let reply = self
                .reply_so_far(&id, question.kind)
                .map_err(|_| Unanswered::Unavailable)?;
            if let Some(answer) = reply {
                return answer;
            }
            match wait(self.client.stream(), &self.caller, deadline) {
                Woken::Core => {}
                Woken::CallerLeft => return Err(Unanswered::CallerGone),
                Woken::Deadline => {
                    self.close_session();
                    return Err(Unanswered::TimedOut);
                }
            }
        }
    }
}

fn answer(kind: Kind, data: &Value) -> Result<Answer, Unanswered> {
    if kind != Kind::Passphrase {
        return Ok(Answer(String::new()));
    }
    let text = data.get("text").and_then(Value::as_str);
    text.map(|text| Answer(text.to_owned()))
        .ok_or(Unanswered::Unavailable)
}

fn wait(core: &UnixStream, caller: &impl AsFd, deadline: Option<Instant>) -> Woken {
    loop {
        let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        let left = left.and_then(|left| Timespec::try_from(left).ok());
        let mut watched = [
            PollFd::new(core, PollFlags::IN),
            PollFd::new(caller, PollFlags::empty()),
        ];
        match event::poll(&mut watched, left.as_ref()) {
            Ok(0) => return Woken::Deadline,
            Ok(_) if watched[1].revents().is_empty() => return Woken::Core,
            Err(Errno::INTR) => {}
            Ok(_) | Err(_) => return Woken::CallerLeft,
        }
    }
}
