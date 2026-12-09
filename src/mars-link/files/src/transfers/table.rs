use std::collections::HashMap;
use std::time::Duration;
use std::time::Instant;

use mars_link_proto::PublicKey;
use tokio::sync::mpsc;

use super::TransferId;
use super::types::FileInfo;
use crate::layout::Position;
use crate::receiving::ReceiverInput;
use crate::sending::SenderInput;
use crate::wire;

const TELL_AGAIN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Table {
    pub(super) live: HashMap<TransferId, Entry>,
    pub(super) ended: HashMap<TransferId, Ended>,
}

pub(super) enum Entry {
    Sending {
        peer: PublicKey,
        input: mpsc::UnboundedSender<SenderInput>,
        background: bool,
    },
    Offered {
        peer: PublicKey,
        files: Vec<FileInfo>,
    },
    Receiving {
        peer: PublicKey,
        input: mpsc::UnboundedSender<ReceiverInput>,
    },
}

impl Entry {
    pub(super) fn peer(&self) -> PublicKey {
        match self {
            Self::Sending { peer, .. }
            | Self::Offered { peer, .. }
            | Self::Receiving { peer, .. } => *peer,
        }
    }
}

pub(super) struct Ended {
    pub(super) peer: PublicKey,
    pub(super) at: Instant,
    pub(super) afterwards: Afterwards,
    pub(super) told_at: Option<Instant>,
}

#[derive(Clone, Copy)]
pub(crate) enum Afterwards {
    Nothing,
    Ack(Position),
    Cancel(&'static str),
}

impl Table {
    pub(super) fn incoming_from(&self, peer: PublicKey) -> usize {
        self.live
            .values()
            .filter(|entry| {
                matches!(entry, Entry::Offered { .. } | Entry::Receiving { .. })
                    && entry.peer() == peer
            })
            .count()
    }

    pub(super) fn after_the_end(
        &mut self,
        transfer: TransferId,
        peer: PublicKey,
    ) -> Option<Vec<u8>> {
        let ended = self.ended.entry(transfer).or_insert(Ended {
            peer,
            at: Instant::now(),
            afterwards: Afterwards::Cancel(wire::UNKNOWN),
            told_at: None,
        });
        if ended.peer != peer || ended.told_at.is_some_and(|at| at.elapsed() < TELL_AGAIN) {
            return None;
        }
        ended.told_at = Some(Instant::now());
        match ended.afterwards {
            Afterwards::Nothing => None,
            Afterwards::Ack(end) => Some(wire::ack(transfer, end, false)),
            Afterwards::Cancel(reason) => Some(wire::cancel(transfer, reason)),
        }
    }
}
