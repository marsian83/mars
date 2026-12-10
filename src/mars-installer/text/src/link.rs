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
        let mut line = serde_json::to_vec(msg).expect("a request has only string keys");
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
        let Ok(msg) = serde_json::from_str::<EngineMsg>(&line) else {
            continue;
        };
        if events.send(Event::Engine(msg)).is_err() {
            return;
        }
    }
    events.send(Event::EngineLost).ok();
}
