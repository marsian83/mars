use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::thread;

use mars_install_proto::ClientMsg;
use mars_install_proto::EngineMsg;
use mars_install_proto::RequestRefusal;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::event::Event;

pub(crate) struct Link {
    stream: UnixStream,
}

impl Link {
    pub(crate) fn connect(socket: &Path, events: Sender<Event>) -> io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        let reader = stream.try_clone()?;
        thread::Builder::new()
            .name("engine".to_owned())
            .spawn(move || read_engine(reader, &events))?;
        Ok(Self { stream })
    }

    pub(crate) fn send_unless_gone(&mut self, msg: &ClientMsg) {
        let mut line =
            Zeroizing::new(serde_json::to_vec(msg).expect("a request has only string keys"));
        line.push(b'\n');
        self.stream.write_all(&line).ok();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stream.shutdown(Shutdown::Both).ok();
    }
}

fn read_engine(stream: UnixStream, events: &Sender<Event>) {
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else {
            break;
        };
        let line = Zeroizing::new(line);
        let Some(msg) = engine_msg_of(&line) else {
            continue;
        };
        if events.send(Event::Engine(msg)).is_err() {
            return;
        }
    }
    events.send(Event::EngineLost).ok();
}

fn engine_msg_of(line: &str) -> Option<EngineMsg> {
    match serde_json::from_str::<EngineMsg>(line) {
        Ok(msg) => Some(msg),
        Err(_) => {
            let id = serde_json::from_str::<Value>(line)
                .ok()?
                .get("id")?
                .as_u64()?;
            Some(EngineMsg::Reply {
                id,
                refused: Some(RequestRefusal::BadMessage),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_the_front_end_cannot_read_is_refused_for_its_id() {
        let msg = engine_msg_of(r#"{"t":"reply","id":4,"refused":{"code":"new_code"}}"#);
        assert!(
            msg == Some(EngineMsg::Reply {
                id: 4,
                refused: Some(RequestRefusal::BadMessage)
            })
        );
        assert!(engine_msg_of(r#"{"t":"new_fact"}"#).is_none());
    }
}
