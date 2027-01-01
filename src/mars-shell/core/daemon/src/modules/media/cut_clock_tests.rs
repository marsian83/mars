use serde_json::{Value, json};

use super::lyrics::{FoundLyrics, Lyrics, LyricsSource, timed_to_video};
use super::sponsor::Cut;
use super::view::{LyricsState, lyrics_topic};

const VIDEO_LENGTH: f64 = 312.7;
const ALBUM_LENGTH: f64 = 310.72;
const SKIT: Cut = Cut {
    start: 158.658,
    end: 170.234,
};

fn video_cuts() -> Vec<Cut> {
    vec![
        Cut {
            start: 0.0,
            end: 1.258,
        },
        SKIT,
        Cut {
            start: 304.961,
            end: 312.681,
        },
    ]
}

fn lines_every_two_seconds(skip: Option<Cut>) -> Value {
    let mut synced = Vec::new();
    let mut words = Vec::new();
    let mut t = 15.27;
    while t < 265.0 {
        if skip.is_none_or(|c| t < c.start || t >= c.end) {
            synced.push(json!([t, "a sung line"]));
            words.push(json!([[t, 0.4, "a "], [t + 0.4, 0.8, "line"]]));
        }
        t += 2.0;
    }
    json!({"synced": synced, "words": words, "duration": ALBUM_LENGTH})
}

#[test]
fn album_lyrics_sung_through_a_mid_video_skit_are_read_through_the_cuts() {
    let album = lines_every_two_seconds(None);
    assert!(!timed_to_video(&album, VIDEO_LENGTH, &video_cuts()));
}

#[test]
fn lyrics_that_pause_over_the_skit_stay_on_the_video_clock() {
    let video = lines_every_two_seconds(Some(SKIT));
    assert!(timed_to_video(&video, VIDEO_LENGTH, &video_cuts()));
}

#[test]
fn words_after_the_skit_land_past_it_in_video_time() {
    let found = FoundLyrics {
        lyrics: Some(Lyrics {
            rows: lines_every_two_seconds(None),
            source: LyricsSource::NetEase,
        }),
        cuts: video_cuts(),
    };
    let topic = lyrics_topic("key", LyricsState::Found(&found), 0.0);
    let after_skit = topic["lines"]
        .as_array()
        .and_then(|lines| lines.iter().find(|l| l["t"].as_f64() > Some(SKIT.start)))
        .expect("a line after the skit starts");
    let line_start = after_skit["t"].as_f64().unwrap_or(0.0);
    let first_word = after_skit["words"][0]["t"].as_f64().unwrap_or(0.0);
    assert!(line_start >= SKIT.end);
    assert!((first_word - line_start).abs() < 1e-9);
}
