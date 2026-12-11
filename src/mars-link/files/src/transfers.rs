use std::sync::Arc;
use std::sync::Mutex;

use mars_link_core::NodeHandle;
use mars_link_proto::PublicKey;
use tokio::sync::mpsc;

use crate::layout::Layout;
use crate::receiving;
use crate::receiving::ReceiverInput;
use crate::sending;
use crate::sending::Outgoing;
use crate::sending::SenderInput;
use crate::wire;
use table::Entry;

mod shared;
mod table;
mod types;

pub(crate) use shared::Shared;
pub(crate) use table::Afterwards;
pub use types::AppUpdate;
pub use types::ClipboardCopy;
pub use types::Failure;
pub use types::FileInfo;
pub use types::Outcome;
pub use types::ReadyFiles;
pub use types::Refusal;
pub use types::Sinks;
pub use types::Sources;
pub use types::TransferEvent;
pub use types::TransferId;

enum Purpose {
    Files,
    AppUpdate(AppUpdate),
    Clipboard(ClipboardCopy),
}

#[derive(Clone)]
pub struct Transfers {
    shared: Arc<Shared>,
}

impl Transfers {
    #[must_use]
    pub fn new(node: NodeHandle) -> (Self, mpsc::UnboundedReceiver<TransferEvent>) {
        let (events, heard) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            node,
            events,
            table: Mutex::default(),
        });
        (Self { shared }, heard)
    }

    #[must_use]
    pub fn on_message(&self, peer: PublicKey, message: &[u8]) -> bool {
        match wire::read(message) {
            None => false,
            Some(Ok(message)) => {
                self.shared.route(peer, message);
                true
            }
            Some(Err(error)) => {
                log::debug!("{peer}: {error}");
                true
            }
        }
    }

    #[must_use]
    pub fn send(
        &self,
        peer: PublicKey,
        files: Vec<FileInfo>,
        sources: Box<dyn Sources>,
    ) -> TransferId {
        self.start_sending(peer, files, sources, Purpose::Files)
    }

    #[must_use]
    pub fn send_app_update(
        &self,
        peer: PublicKey,
        file: FileInfo,
        source: Box<dyn Sources>,
        app: AppUpdate,
    ) -> TransferId {
        self.start_sending(peer, vec![file], source, Purpose::AppUpdate(app))
    }

    #[must_use]
    pub fn send_clipboard(
        &self,
        peer: PublicKey,
        file: FileInfo,
        source: Box<dyn Sources>,
        copy: ClipboardCopy,
    ) -> TransferId {
        self.start_sending(peer, vec![file], source, Purpose::Clipboard(copy))
    }

    fn start_sending(
        &self,
        peer: PublicKey,
        files: Vec<FileInfo>,
        sources: Box<dyn Sources>,
        purpose: Purpose,
    ) -> TransferId {
        let (app, clipboard) = match purpose {
            Purpose::Files => (None, None),
            Purpose::AppUpdate(app) => (Some(app), None),
            Purpose::Clipboard(copy) => (None, Some(copy)),
        };
        let transfer = TransferId::random();
        let (input, heard) = mpsc::unbounded_channel();
        let entry = Entry::Sending {
            peer,
            input,
            background: app.is_some(),
        };
        self.shared.table().live.insert(transfer, entry);
        let outgoing = Outgoing {
            transfer,
            peer,
            files,
            sources,
            app,
            clipboard,
        };
        tokio::spawn(sending::run(Arc::clone(&self.shared), outgoing, heard));
        transfer
    }

    #[must_use]
    pub fn accept(&self, transfer: TransferId, sinks: Box<dyn Sinks>) -> bool {
        let (input, heard) = mpsc::unbounded_channel();
        let (peer, files) = {
            let mut table = self.shared.table();
            let Some(Entry::Offered { peer, files }) = table.live.remove(&transfer) else {
                return false;
            };
            table
                .live
                .insert(transfer, Entry::Receiving { peer, input });
            (peer, files)
        };
        let Some(layout) = Layout::new(files.iter().map(|file| file.size).collect()) else {
            return false;
        };
        let incoming = receiving::Incoming {
            transfer,
            peer,
            layout,
            sinks,
        };
        tokio::spawn(receiving::run(Arc::clone(&self.shared), incoming, heard));
        true
    }

    #[must_use]
    pub fn refuse(&self, transfer: TransferId, refusal: Refusal) -> bool {
        let peer = {
            let mut table = self.shared.table();
            let Some(Entry::Offered { peer, .. }) = table.live.remove(&transfer) else {
                return false;
            };
            peer
        };
        let answer = match refusal {
            Refusal::NoSpace { free } => {
                wire::answer(transfer, Some((wire::REFUSED_SPACE, Some(free))))
            }
            Refusal::Declined => wire::answer(transfer, Some((wire::REFUSED_DECLINED, None))),
        };
        self.shared.tell(peer, answer);
        self.shared
            .finish(transfer, Outcome::Refused(refusal), Afterwards::Nothing);
        true
    }

    #[must_use]
    pub fn cancel(&self, transfer: TransferId) -> bool {
        let table = self.shared.table();
        match table.live.get(&transfer) {
            Some(Entry::Sending { input, .. }) => input.send(SenderInput::CancelHere).is_ok(),
            Some(Entry::Receiving { input, .. }) => input.send(ReceiverInput::CancelHere).is_ok(),
            Some(Entry::Offered { .. }) => {
                drop(table);
                self.refuse(transfer, Refusal::Declined)
            }
            None => false,
        }
    }
}
