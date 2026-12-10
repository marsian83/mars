use super::super::pw::Model;
use super::reading;

#[must_use]
pub(super) fn microphones(model: &Model, listed_readers: &[u32], default: Option<u32>) -> Vec<u32> {
    let read = reading::sources_read_by(model, listed_readers);
    if read.is_empty() {
        return default.into_iter().collect();
    }
    read
}

#[must_use]
pub(in super::super) fn all_muted(microphones: &[u32], muted: impl Fn(u32) -> bool) -> bool {
    !microphones.is_empty() && microphones.iter().all(|&microphone| muted(microphone))
}
