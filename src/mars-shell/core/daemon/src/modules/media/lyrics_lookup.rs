use tokio::time::Instant;

use super::lyrics::FoundLyrics;

#[derive(Default)]
pub(super) struct LyricsLookup {
    pub(super) key: String,
    pub(super) found: Option<FoundLyrics>,
    pub(super) job: u64,
    pub(super) offset: f64,
    pub(super) caption_seq: u64,
}

pub(super) struct Prefetch {
    pub(super) key: String,
    pub(super) at: Instant,
}

pub(super) struct LyricsAnswer {
    pub(super) job: u64,
    pub(super) found: FoundLyrics,
    pub(super) saved_shift: Option<f64>,
}
