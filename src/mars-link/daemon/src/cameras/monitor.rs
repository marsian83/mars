use std::io;
use std::path::Path;

use mars_link_camera::feed::FeedReader;
use mars_link_camera::feed::FromMonitor;
use mars_link_camera::feed::ToMonitor;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::net::unix::OwnedReadHalf;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::Event;

const FRAMES_QUEUED: usize = 30;
const READ_SIZE: usize = 4096;

pub(super) struct MonitorLink {
    control: mpsc::UnboundedSender<Vec<u8>>,
    frames: mpsc::Sender<Vec<u8>>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl MonitorLink {
    pub(super) async fn connect(
        path: &Path,
        generation: u64,
        events: &mpsc::UnboundedSender<Event>,
    ) -> io::Result<Self> {
        let (read, write) = UnixStream::connect(path).await?.into_split();
        let (control, control_queue) = mpsc::unbounded_channel();
        let (frames, frame_queue) = mpsc::channel(FRAMES_QUEUED);
        let reader = tokio::spawn(read_monitor(read, generation, events.clone()));
        let writer = tokio::spawn(write_monitor(
            write,
            control_queue,
            frame_queue,
            generation,
            events.clone(),
        ));
        Ok(Self {
            control,
            frames,
            reader,
            writer,
        })
    }

    pub(super) fn tell(&self, message: &ToMonitor) {
        self.control.send(message.message()).ok();
    }

    pub(super) fn frame(&self, message: Vec<u8>) -> bool {
        self.frames.try_send(message).is_ok()
    }
}

impl Drop for MonitorLink {
    fn drop(&mut self) {
        self.reader.abort();
        self.writer.abort();
    }
}

async fn read_monitor(
    mut stream: OwnedReadHalf,
    generation: u64,
    events: mpsc::UnboundedSender<Event>,
) {
    let mut feed = FeedReader::default();
    let mut buffer = vec![0; READ_SIZE];
    loop {
        match feed.next_message() {
            Ok(Some((kind, payload))) => {
                match FromMonitor::read(kind, payload) {
                    Some(heard) => {
                        let heard = Some(heard);
                        if events.send(Event::Monitor { generation, heard }).is_err() {
                            return;
                        }
                    }
                    None => log::debug!("mars-camera sent a message of type {kind} not read here"),
                }
                continue;
            }
            Ok(None) => {}
            Err(_) => {
                log::warn!("mars-camera sent a message too large to be one; closing the feed");
                break;
            }
        }
        match stream.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => feed.push(&buffer[..read]),
            Err(error) => {
                log::debug!("the camera feed failed: {error}");
                break;
            }
        }
    }
    let heard = None;
    events.send(Event::Monitor { generation, heard }).ok();
}

async fn write_monitor(
    mut stream: OwnedWriteHalf,
    mut control: mpsc::UnboundedReceiver<Vec<u8>>,
    mut frames: mpsc::Receiver<Vec<u8>>,
    generation: u64,
    events: mpsc::UnboundedSender<Event>,
) {
    loop {
        let message = tokio::select! {
            biased;
            message = control.recv() => message,
            message = frames.recv() => message,
        };
        let Some(message) = message else {
            return;
        };
        if let Err(error) = stream.write_all(&message).await {
            log::debug!("the camera feed failed: {error}");
            let heard = None;
            events.send(Event::Monitor { generation, heard }).ok();
            return;
        }
    }
}
