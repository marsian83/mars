use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;

use super::wayland::Offer;

pub(crate) const UNKNOWN_TIME: u64 = 0;

const TEXT_DOMAIN: &[u8] = b"text\0";

pub(crate) type Fingerprint = [u8; 32];

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Copied {
    Text(String),
    Picture { mime: String, hash: Fingerprint },
}

impl Copied {
    pub(crate) fn picture(mime: &str, bytes: &[u8]) -> Self {
        Self::Picture {
            mime: mime.to_owned(),
            hash: picture_hash(bytes),
        }
    }

    fn fingerprint(&self) -> Fingerprint {
        match self {
            Self::Text(text) => {
                let mut hasher = Sha256::new();
                hasher.update(TEXT_DOMAIN);
                hasher.update(text.as_bytes());
                let digest = hasher.finalize();
                std::array::from_fn(|index| digest[index])
            }
            Self::Picture { hash, .. } => *hash,
        }
    }
}

pub(crate) fn picture_hash(bytes: &[u8]) -> Fingerprint {
    let digest = Sha256::digest(bytes);
    std::array::from_fn(|index| digest[index])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Arrival {
    pub(crate) timestamp: u64,
    pub(crate) connect: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Saved {
    changed_at_ms: u64,
    fingerprint: Option<Fingerprint>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Unread {
    offer: Offer,
    since_ms: u64,
    starting: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Resolved {
    Same,
    Changed,
    Started,
}

#[derive(Default)]
pub(crate) struct Known {
    copied: Option<Copied>,
    fingerprint: Option<Fingerprint>,
    changed_at_ms: u64,
    changed_here_ms: u64,
    change_time_sure: bool,
    unread: Option<Unread>,
}

impl Known {
    pub(crate) fn restored(saved: Saved) -> Self {
        Self {
            fingerprint: saved.fingerprint,
            changed_at_ms: saved.changed_at_ms,
            change_time_sure: saved.changed_at_ms != UNKNOWN_TIME,
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self) -> Saved {
        Saved {
            changed_at_ms: self.changed_at_ms,
            fingerprint: self.fingerprint,
        }
    }

    pub(crate) fn noticed(&mut self, offer: Offer, now_ms: u64, starting: bool) {
        if starting && offer == Offer::Nothing {
            return;
        }
        self.unread = Some(Unread {
            offer,
            since_ms: now_ms,
            starting,
        });
    }

    pub(crate) fn unread(&self) -> Option<&Offer> {
        self.unread.as_ref().map(|unread| &unread.offer)
    }

    pub(crate) fn resolve(&mut self, copied: Option<Copied>) -> Resolved {
        let Some(unread) = self.unread.take() else {
            return Resolved::Same;
        };
        let fingerprint = copied.as_ref().map(Copied::fingerprint);
        let same = fingerprint.is_some() && fingerprint == self.fingerprint;
        self.copied = copied;
        if same {
            return Resolved::Same;
        }
        self.fingerprint = fingerprint;
        self.changed_at_ms = unread.since_ms;
        self.changed_here_ms = unread.since_ms;
        self.change_time_sure = !unread.starting;
        if unread.starting {
            Resolved::Started
        } else {
            Resolved::Changed
        }
    }

    pub(crate) fn wants(&self, arrival: Arrival) -> bool {
        !arrival.connect
            || (arrival.timestamp != UNKNOWN_TIME && arrival.timestamp > self.last_change_ms())
    }

    pub(crate) fn arrived(&mut self, copied: Copied, arrival: Arrival, now_ms: u64) -> bool {
        if !self.wants(arrival) {
            return false;
        }
        let fingerprint = copied.fingerprint();
        if self.unread.is_none() && self.fingerprint == Some(fingerprint) {
            return false;
        }
        self.copied = Some(copied);
        self.fingerprint = Some(fingerprint);
        self.changed_at_ms = now_ms;
        self.change_time_sure = true;
        self.unread = None;
        true
    }

    pub(crate) fn changed_here_since(&self, at_ms: u64) -> bool {
        let here_ms = self
            .unread
            .as_ref()
            .map_or(self.changed_here_ms, |unread| unread.since_ms);
        here_ms > at_ms
    }

    pub(crate) fn latest(&self) -> Option<(&Copied, u64)> {
        if !self.change_time_sure || self.unread.is_some() {
            return None;
        }
        self.copied
            .as_ref()
            .map(|copied| (copied, self.changed_at_ms))
    }

    fn last_change_ms(&self) -> u64 {
        self.unread
            .as_ref()
            .map_or(self.changed_at_ms, |unread| unread.since_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE: Arrival = Arrival {
        timestamp: UNKNOWN_TIME,
        connect: false,
    };

    fn text(words: &str) -> Copied {
        Copied::Text(words.to_owned())
    }

    fn copied_here(known: &mut Known, copied: Copied, now_ms: u64) -> Resolved {
        known.noticed(Offer::Text, now_ms, false);
        known.resolve(Some(copied))
    }

    fn link_open(timestamp: u64) -> Arrival {
        Arrival {
            timestamp,
            connect: true,
        }
    }

    #[test]
    fn a_first_start_with_nothing_saved_never_sends_on_a_link() {
        let mut known = Known::default();
        known.noticed(Offer::Text, 10, true);
        assert_eq!(known.resolve(Some(text("from before"))), Resolved::Started);
        assert!(known.latest().is_none());
        assert!(!known.wants(link_open(9)));
        assert!(known.wants(link_open(11)));
        assert_eq!(
            copied_here(&mut known, text("from before"), 20),
            Resolved::Same
        );
    }

    #[test]
    fn a_restart_keeps_the_saved_time_when_the_copy_is_the_same() {
        let mut before = Known::default();
        copied_here(&mut before, text("kept"), 500);
        let mut known = Known::restored(before.saved());
        known.noticed(Offer::Text, 2_000, true);
        assert!(!known.wants(link_open(1_000)));
        assert_eq!(known.resolve(Some(text("kept"))), Resolved::Same);
        assert!(known.wants(link_open(1_000)));
        assert_eq!(known.latest(), Some((&text("kept"), 500)));
    }

    #[test]
    fn a_restart_with_another_copy_counts_it_as_changed_at_the_start() {
        let mut before = Known::default();
        copied_here(&mut before, text("old"), 500);
        let mut known = Known::restored(before.saved());
        known.noticed(Offer::Text, 2_000, true);
        assert_eq!(known.resolve(Some(text("new"))), Resolved::Started);
        assert!(!known.wants(link_open(1_000)));
        assert!(known.latest().is_none());
    }

    #[test]
    fn an_empty_clipboard_at_the_start_is_no_change() {
        let mut known = Known::default();
        known.noticed(Offer::Nothing, 2_000, true);
        assert!(known.wants(link_open(1_000)));
    }

    #[test]
    fn a_copy_left_unread_is_newer_than_an_older_link_copy() {
        let mut known = Known::default();
        copied_here(&mut known, text("first"), 100);
        known.noticed(Offer::Text, 300, false);
        assert!(known.latest().is_none());
        assert!(!known.wants(link_open(200)));
        assert!(known.changed_here_since(200));
        assert_eq!(known.resolve(Some(text("second"))), Resolved::Changed);
        assert_eq!(known.latest(), Some((&text("second"), 300)));
    }

    #[test]
    fn a_copy_set_here_comes_back_from_the_watcher_and_is_not_sent_again() {
        let mut known = Known::default();
        assert!(known.arrived(text("from the tablet"), LIVE, 10));
        assert_eq!(
            copied_here(&mut known, text("from the tablet"), 11),
            Resolved::Same
        );
        assert_eq!(
            copied_here(&mut known, text("typed here"), 12),
            Resolved::Changed
        );
        assert!(!known.changed_here_since(12));
        assert!(known.changed_here_since(11));
        assert!(known.arrived(text("from the phone"), LIVE, 20));
        assert!(!known.changed_here_since(15));
    }

    #[test]
    fn a_picture_is_the_same_copy_only_with_the_same_bytes() {
        let mut known = Known::default();
        let picture = Copied::picture("image/png", b"pixels");
        assert!(known.arrived(picture.clone(), LIVE, 10));
        let again = Copied::picture("image/png", b"pixels");
        assert_eq!(copied_here(&mut known, again, 11), Resolved::Same);
        let other = Copied::picture("image/png", b"other pixels");
        assert_eq!(copied_here(&mut known, other, 12), Resolved::Changed);
        assert_ne!(picture, text("pixels"));
    }

    #[test]
    fn on_a_link_only_the_newer_side_wins() {
        let mut known = Known::default();
        copied_here(&mut known, text("here"), 1_000);
        assert!(!known.arrived(text("there"), link_open(900), 1_200));
        assert!(!known.arrived(text("there"), link_open(UNKNOWN_TIME), 1_200));
        assert!(known.arrived(text("there"), link_open(1_100), 1_200));
        assert_eq!(known.latest(), Some((&text("there"), 1_200)));
    }
}
