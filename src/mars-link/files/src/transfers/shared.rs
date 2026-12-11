use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_proto::PublicKey;
use tokio::sync::mpsc;

use super::Afterwards;
use super::Entry;
use super::Outcome;
use super::TransferEvent;
use super::TransferId;
use super::table::Ended;
use super::table::Table;
use super::types::FileInfo;
use crate::layout::Layout;
use crate::names::safe_name;
use crate::receiving::ReceiverInput;
use crate::sending::SenderInput;
use crate::wire;
use crate::wire::Message;

const ENDED_MEMORY: Duration = Duration::from_mins(10);
const MOST_FILES: usize = 100_000;
const MOST_INCOMING_PER_PEER: usize = 8;

pub(crate) struct Shared {
    pub(crate) node: NodeHandle,
    pub(super) events: mpsc::UnboundedSender<TransferEvent>,
    pub(super) table: Mutex<Table>,
}

impl Shared {
    pub(super) fn table(&self) -> MutexGuard<'_, Table> {
        lock(&self.table)
    }

    pub(crate) fn foreground_busy(&self) -> bool {
        self.table().live.values().any(|entry| {
            !matches!(
                entry,
                Entry::Sending {
                    background: true,
                    ..
                }
            )
        })
    }

    pub(crate) fn emit(&self, event: TransferEvent) {
        self.events.send(event).ok();
    }

    pub(crate) fn tell(&self, peer: PublicKey, packet: Vec<u8>) {
        let node = self.node.clone();
        tokio::spawn(async move { node.send(peer, packet).await });
    }

    pub(crate) fn finish(&self, transfer: TransferId, outcome: Outcome, afterwards: Afterwards) {
        {
            let mut table = self.table();
            if let Some(entry) = table.live.remove(&transfer) {
                let ended = Ended {
                    peer: entry.peer(),
                    at: Instant::now(),
                    afterwards,
                    told_at: None,
                };
                table.ended.insert(transfer, ended);
            }
            table
                .ended
                .retain(|_, ended| ended.at.elapsed() < ENDED_MEMORY);
        }
        self.emit(TransferEvent::Ended { transfer, outcome });
    }

    pub(super) fn route(&self, peer: PublicKey, message: Message) {
        let transfer = message.transfer();
        if let Message::Offer(offer) = message {
            self.offered(peer, offer);
            return;
        }
        let mut table = self.table();
        let Some(entry) = table
            .live
            .get(&transfer)
            .filter(|entry| entry.peer() == peer)
        else {
            let reply = matches!(message, Message::Chunk(_))
                .then(|| table.after_the_end(transfer, peer))
                .flatten();
            drop(table);
            if let Some(reply) = reply {
                self.tell(peer, reply);
            }
            return;
        };
        match (entry, message) {
            (Entry::Sending { input, .. }, Message::Answer(answer)) => {
                input.send(SenderInput::Answer(answer)).ok();
            }
            (Entry::Sending { input, .. }, Message::Ack(ack)) => {
                input.send(SenderInput::Ack(ack)).ok();
            }
            (Entry::Sending { input, .. }, Message::Cancel(cancel)) => {
                input.send(SenderInput::CancelThere(cancel.reason)).ok();
            }
            (Entry::Receiving { input, .. }, Message::Chunk(chunk)) => {
                input.send(ReceiverInput::Chunk(chunk)).ok();
            }
            (Entry::Receiving { input, .. }, Message::Cancel(cancel)) => {
                input.send(ReceiverInput::CancelThere(cancel.reason)).ok();
            }
            (Entry::Offered { .. }, Message::Cancel(_)) => {
                drop(table);
                self.finish(
                    transfer,
                    Outcome::Canceled { here: false },
                    Afterwards::Nothing,
                );
            }
            _ => {}
        }
    }

    pub(super) fn offered(&self, peer: PublicKey, offer: wire::Offer) {
        let transfer = offer.transfer;
        let fits = !offer.files.is_empty()
            && offer.files.len() <= MOST_FILES
            && Layout::new(offer.files.iter().map(|file| file.size).collect()).is_some();
        if !fits {
            self.tell(peer, wire::cancel(transfer, wire::FAILED));
            return;
        }
        let files: Vec<FileInfo> = offer
            .files
            .into_iter()
            .map(|file| FileInfo {
                name: safe_name(&file.name),
                ..file
            })
            .collect();
        {
            let mut table = self.table();
            if table.live.contains_key(&transfer) || table.ended.contains_key(&transfer) {
                return;
            }
            if table.incoming_from(peer) >= MOST_INCOMING_PER_PEER {
                drop(table);
                self.tell(peer, wire::cancel(transfer, wire::FAILED));
                return;
            }
            let entry = Entry::Offered {
                peer,
                files: files.clone(),
            };
            table.live.insert(transfer, entry);
        }
        let purpose = wire::purpose(offer.app, offer.clipboard);
        let total: u64 = files.iter().map(|file| file.size).sum();
        log::info!("{peer} offers {} files, {total} bytes", files.len());
        self.emit(TransferEvent::Offered {
            transfer,
            peer,
            files,
            purpose,
        });
    }
}
