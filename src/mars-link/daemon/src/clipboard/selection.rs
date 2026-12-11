use std::io;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;
use tokio::net::unix::pipe;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::time;
use wayland_client::ConnectError;
use wayland_client::Connection;
use wayland_client::DispatchError;
use wayland_client::backend::WaylandError;
use wayland_client::globals::BindError;
use wayland_client::globals::GlobalError;
use wayland_client::globals::registry_queue_init;

use super::offer::Offer;
use super::offer::TEXT_TYPES;
use super::wayland::Desktop;

const ANSWER_WAIT: Duration = Duration::from_secs(3);
const RECONNECT_AFTER: Duration = Duration::from_secs(5);

pub(super) struct Selected {
    pub(super) id: u64,
    pub(super) offer: Offer,
    pub(super) already_there: bool,
}

pub(super) struct Copied {
    pub(super) types: Vec<String>,
    pub(super) bytes: Arc<[u8]>,
}

enum Command {
    Read {
        selection: u64,
        mime: String,
        output: oneshot::Sender<OwnedFd>,
    },
    Set(Copied),
}

#[derive(Debug, thiserror::Error)]
enum Lost {
    #[error("no desktop to connect to: {0}")]
    Connect(#[from] ConnectError),
    #[error("the desktop told nothing about itself: {0}")]
    Globals(#[from] GlobalError),
    #[error("the desktop doesn't share its clipboard: {0}")]
    Bind(#[from] BindError),
    #[error("the desktop is gone: {0}")]
    Dispatch(#[from] DispatchError),
    #[error("the desktop is gone: {0}")]
    Wayland(#[from] WaylandError),
    #[error("the desktop is gone: {0}")]
    Io(#[from] io::Error),
    #[error("the desktop took its clipboard away")]
    Finished,
}

#[derive(Clone)]
pub(super) struct Selection {
    commands: mpsc::UnboundedSender<Command>,
}

impl Selection {
    pub(super) fn follow() -> (Self, mpsc::UnboundedReceiver<Selected>) {
        let (commands, asked) = mpsc::unbounded_channel();
        let (changes, changed) = mpsc::unbounded_channel();
        tokio::spawn(keep_following(asked, changes));
        (Self { commands }, changed)
    }

    pub(super) async fn read(
        &self,
        selection: u64,
        mime: &str,
        largest: usize,
    ) -> io::Result<Option<Vec<u8>>> {
        time::timeout(ANSWER_WAIT, self.read_whole(selection, mime, largest)).await?
    }

    async fn read_whole(
        &self,
        selection: u64,
        mime: &str,
        largest: usize,
    ) -> io::Result<Option<Vec<u8>>> {
        let (output, opened) = oneshot::channel();
        let read = Command::Read {
            selection,
            mime: mime.to_owned(),
            output,
        };
        self.commands.send(read).ok();
        let Ok(source) = opened.await else {
            return Ok(None);
        };
        let limit = u64::try_from(largest).unwrap_or(u64::MAX).saturating_add(1);
        let mut bytes = Vec::new();
        pipe::Receiver::from_owned_fd(source)?
            .take(limit)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() > largest {
            log::debug!("a copy over {largest} bytes stays on the laptop");
            return Ok(None);
        }
        Ok((!bytes.is_empty()).then_some(bytes))
    }

    pub(super) fn set_text(&self, text: &str) {
        self.set(
            TEXT_TYPES.iter().map(|&mime| mime.to_owned()).collect(),
            text.as_bytes(),
        );
    }

    pub(super) fn set_picture(&self, mime: &str, bytes: &[u8]) {
        self.set(vec![mime.to_owned()], bytes);
    }

    fn set(&self, types: Vec<String>, bytes: &[u8]) {
        let copied = Copied {
            types,
            bytes: bytes.into(),
        };
        self.commands.send(Command::Set(copied)).ok();
    }
}

async fn keep_following(
    mut asked: mpsc::UnboundedReceiver<Command>,
    changes: mpsc::UnboundedSender<Selected>,
) {
    let mut selection = 0;
    while !asked.is_closed() {
        if let Err(lost) = follow(&mut asked, &changes, &mut selection).await {
            log::warn!("the clipboard isn't followed: {lost}");
        }
        time::sleep(RECONNECT_AFTER).await;
        while asked.try_recv().is_ok() {}
    }
}

async fn follow(
    asked: &mut mpsc::UnboundedReceiver<Command>,
    changes: &mpsc::UnboundedSender<Selected>,
    selection: &mut u64,
) -> Result<(), Lost> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Desktop>(&connection)?;
    let mut desktop = Desktop::bind(&globals, &queue.handle(), changes.clone(), *selection)?;
    let socket = connection.backend().poll_fd().try_clone_to_owned()?;
    // SAFETY: an OwnedFd stays open and keeps its number for as long as the AsyncFd owns it.
    let socket = unsafe { AsyncFd::register_with_interest(socket, Interest::READABLE) }
        .map_err(io::Error::from)?;
    loop {
        queue.dispatch_pending(&mut desktop)?;
        *selection = desktop.selection();
        if desktop.finished() {
            return Err(Lost::Finished);
        }
        queue.flush()?;
        let Some(reading) = queue.prepare_read() else {
            continue;
        };
        tokio::select! {
            ready = socket.readable() => {
                let mut ready = ready?;
                match reading.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                        ready.clear_ready();
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            command = asked.recv() => {
                drop(reading);
                match command {
                    Some(command) => obey(&mut desktop, command)?,
                    None => return Ok(()),
                }
            }
        }
    }
}

fn obey(desktop: &mut Desktop, command: Command) -> io::Result<()> {
    match command {
        Command::Read {
            selection,
            mime,
            output,
        } => {
            let (source, into) = io::pipe()?;
            if desktop.receive(selection, mime, &into) {
                output.send(source.into()).ok();
            }
        }
        Command::Set(copied) => desktop.set(copied),
    }
    Ok(())
}
