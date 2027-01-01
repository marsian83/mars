use std::sync::Arc;

use tokio::time::Instant;

use super::lyrics::{self, FoundLyrics};
use super::lyrics_lookup::{LyricsAnswer, LyricsLookup, Prefetch};
use super::players::Track;
use super::view::{self, LyricsState};
use super::watcher::{OFFSET_FILE_NAME, PREFETCH_AFTER, Watcher};
use crate::util::now_s;

impl Watcher {
    pub(super) fn publish_lyrics_state(&self, key: &str, state: LyricsState<'_>) {
        self.ctx
            .state("media.lyrics", view::lyrics_topic(key, state, 0.0));
    }

    pub(super) fn lyrics_for(&mut self, track: Option<&Track>, playing: bool) {
        let Some(track) = track else {
            self.prefetch = None;
            if !self.lyrics.key.is_empty() {
                self.lyrics = LyricsLookup {
                    job: self.lyrics.job + 1,
                    ..LyricsLookup::default()
                };
                self.publish_lyrics_state("", LyricsState::None);
            }
            return;
        };
        let key = lyrics::lyrics_key(&track.title, &track.url, track.length);
        if key == self.lyrics.key {
            self.prefetch = None;
            return;
        }
        if !self.surfaces.following() && !self.prefetch_due(&key, playing) {
            return;
        }
        self.prefetch = None;
        self.lyrics.key.clone_from(&key);
        self.lyrics.found = None;
        self.lyrics.offset = 0.0;
        self.lyrics.job += 1;
        self.publish_lyrics_state(&key, LyricsState::Loading);
        self.look_up_lyrics(track.clone());
    }

    fn prefetch_due(&mut self, key: &str, playing: bool) -> bool {
        if !playing {
            self.prefetch = None;
            return false;
        }
        if let Some(prefetch) = self.prefetch.as_ref().filter(|p| p.key == key) {
            return Instant::now() >= prefetch.at;
        }
        self.prefetch = Some(Prefetch {
            key: key.to_string(),
            at: Instant::now() + PREFETCH_AFTER,
        });
        false
    }

    pub(super) async fn retry_missing_lyrics(&mut self) {
        let missing = self
            .lyrics
            .found
            .as_ref()
            .is_some_and(|found| found.lyrics.is_none());
        if !missing {
            return;
        }
        self.lyrics.key.clear();
        self.publish().await;
    }

    fn look_up_lyrics(&self, track: Track) {
        let job = self.lyrics.job;
        let http = Arc::clone(&self.http);
        let cache = self.cache.clone();
        let key = self.lyrics.key.clone();
        let answers = self.answers_tx.clone();
        tokio::task::spawn_blocking(move || {
            let wanted = lyrics::Track {
                names: track.names(),
                length: track.length,
            };
            let found = lyrics::find_lyrics(http.as_ref(), &cache, &wanted, now_s());
            let saved_shift = found
                .lyrics
                .as_ref()
                .and_then(|l| view::saved_shift(&cache, &key, &l.rows));
            let answer = LyricsAnswer {
                job,
                found,
                saved_shift,
            };
            if answers.send(answer).is_err() {
                log::debug!("media: lyrics found after the module stopped");
            }
        });
    }

    pub(super) fn lyrics_answered(&mut self, answer: LyricsAnswer) {
        if answer.job == self.lyrics.job {
            self.lyrics_found(answer.found, answer.saved_shift);
        }
    }

    fn lyrics_found(&mut self, found: FoundLyrics, saved_shift: Option<f64>) {
        let set_by_hand =
            lyrics::load_offset(&self.runtime.join(OFFSET_FILE_NAME), &self.lyrics.key);
        let offset = set_by_hand.or(saved_shift).unwrap_or(0.0);
        self.lyrics.offset = offset;
        let found = self.lyrics.found.insert(found);
        self.ctx.state(
            "media.lyrics",
            view::lyrics_topic(&self.lyrics.key, LyricsState::Found(found), offset),
        );
    }
}
