use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::hidden;
use super::lyrics::synced_of;
use super::mpris;
use super::players::{Player, Reading};
use super::sponsor::to_song;
use super::view::{self, LyricsState};
use super::{OFFSET_FILE_NAME, Watcher};
use crate::mailbox::{Cmd, CmdError};
use crate::util::{now_s, py};

const SKIP_DEBOUNCE: Duration = Duration::from_millis(700);
const LYRICS_NUDGE_SECS: f64 = 0.5;
const TRACK_ID: &str = "mpris:trackid";

type Answer = Result<Value, CmdError>;

fn method_of(command: &str) -> Option<&'static str> {
    match command {
        "play-pause" => Some("PlayPause"),
        "play" => Some("Play"),
        "pause" => Some("Pause"),
        "stop" => Some("Stop"),
        "next" => Some("Next"),
        "previous" => Some("Previous"),
        _ => None,
    }
}

fn number_arg(args: &Value, name: &str, wanted: &str) -> Result<f64, CmdError> {
    args.get(name)
        .and_then(Value::as_f64)
        .ok_or_else(|| CmdError::bad_request(format!("{name}: {wanted}")))
}

fn failed(what: &str, error: &zbus::Error) -> CmdError {
    CmdError::new("failed", format!("{what}: {error}"))
}

fn rounded_to_hundredths(seconds: f64) -> f64 {
    format!("{seconds:.2}").parse().unwrap_or(seconds)
}

fn shift_caption(offset: f64) -> String {
    if offset == 0.0 {
        return "Lyrics as timed".into();
    }
    let way = if offset > 0.0 { "later" } else { "earlier" };
    format!("Lyrics {} s {way}", py::g(offset.abs()))
}

impl Watcher {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            verb @ ("media.control" | "media.seek" | "media.pick" | "media.shift"
            | "media.mark_line") => match self.ctx.acting() {
                Ok(()) => self.act(verb, &cmd.args).await,
                Err(denied) => Err(denied),
            },
            "media.music_wallpaper" => self.music_wallpaper_asked(&cmd.args).await,
            "media.lyrics_retry" => match self.ctx.acting() {
                Ok(()) => {
                    self.retry_missing_lyrics().await;
                    Ok(json!({}))
                }
                Err(denied) => Err(denied),
            },
            other => Err(CmdError::unknown(format!("no command {other}"))),
        };
        cmd.reply.send(answer);
    }

    async fn act(&mut self, verb: &str, args: &Value) -> Answer {
        match verb {
            "media.control" => self.control(args).await,
            "media.seek" => {
                self.seek(number_arg(args, "pos", "seconds into the track")?)
                    .await
            }
            "media.pick" => self.pick(args).await,
            "media.shift" => {
                let by = number_arg(args, "by", "steps later (or earlier, below 0)")?;
                self.shift_lyrics(|offset| offset + by * LYRICS_NUDGE_SECS)
            }
            _ => self.mark_line(args),
        }
    }

    fn shown_player(&mut self) -> Result<Player, CmdError> {
        self.players
            .current()
            .ok_or_else(|| CmdError::not_found("no player is shown".into()))
    }

    fn skip_too_soon(&mut self, args: &Value) -> bool {
        if args.get("debounce").and_then(Value::as_bool) == Some(false) {
            return false;
        }
        let now = Instant::now();
        let too_soon = self
            .last_skip
            .is_some_and(|at| now.duration_since(at) < SKIP_DEBOUNCE);
        if !too_soon {
            self.last_skip = Some(now);
        }
        too_soon
    }

    async fn control(&mut self, args: &Value) -> Answer {
        let command = args.get("cmd").and_then(Value::as_str).unwrap_or("");
        let method = method_of(command).ok_or_else(|| {
            CmdError::bad_request("cmd: play-pause, play, pause, stop, next or previous".into())
        })?;
        let player = self.shown_player()?;
        if matches!(command, "next" | "previous") && self.skip_too_soon(args) {
            return Ok(json!({}));
        }
        mpris::call(&self.conn, &player.instance, method)
            .await
            .map_err(|e| failed(command, &e))?;
        Ok(json!({}))
    }

    async fn seek(&mut self, position: f64) -> Answer {
        let player = self.shown_player()?;
        let track_id = player
            .meta
            .get(TRACK_ID)
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::new("failed", "the player names no track".into()))?;
        mpris::set_position(&self.conn, &player.instance, track_id, position)
            .await
            .map_err(|e| failed("seek", &e))?;
        self.players.seeked_to(&player.instance, position, now_s());
        self.sent = None;
        self.publish().await;
        Ok(json!({}))
    }

    async fn pick(&mut self, args: &Value) -> Answer {
        let instance = args
            .get("player")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request("player: a tab's id".into()))?;
        if hidden::is_hidden_key(instance) {
            let hidden = self.hidden_sources().await;
            if !hidden.iter().any(|h| h.key == instance) {
                return Err(CmdError::not_found(format!("no source {instance}")));
            }
            self.peek = Some(instance.to_string());
        } else if self.players.pick(instance) {
            self.peek = None;
        } else {
            return Err(CmdError::not_found(format!("no player {instance}")));
        }
        self.publish().await;
        Ok(json!({}))
    }

    fn mark_line(&mut self, args: &Value) -> Answer {
        let index = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|i| usize::try_from(i).ok())
            .ok_or_else(|| CmdError::bad_request("index: a line's place".into()))?;
        let player = self.shown_player()?;
        let position = self
            .players
            .position(&player.instance, Reading::Estimate, now_s())
            .ok_or_else(|| CmdError::new("failed", "the player tells no position".into()))?;
        let found = self
            .lyrics
            .found
            .as_ref()
            .ok_or_else(|| CmdError::not_found("no lyrics are shown".into()))?;
        let lines = found
            .lyrics
            .as_ref()
            .map(|l| synced_of(&l.rows))
            .unwrap_or_default();
        let line = lines
            .get(index)
            .ok_or_else(|| CmdError::not_found(format!("no line {index}")))?;
        let sung_at = to_song(position, &found.cuts);
        let line_at = line.at;
        self.shift_lyrics(|_| sung_at - line_at)
    }

    fn shift_lyrics(&mut self, to: impl FnOnce(f64) -> f64) -> Answer {
        let Some(found) = &self.lyrics.found else {
            return Err(CmdError::not_found("no lyrics are shown".into()));
        };
        let offset = rounded_to_hundredths(to(self.lyrics.offset));
        self.lyrics.offset = offset;
        self.lyrics.caption_seq += 1;
        let saved = json!({"key": self.lyrics.key, "offset": offset}).to_string();
        let file = self.runtime.join(OFFSET_FILE_NAME);
        if let Err(e) = fs::write(&file, saved) {
            log::warn!("media: writing {}: {e}", file.display());
        }
        let mut topic = view::lyrics_topic(&self.lyrics.key, LyricsState::Found(found), offset);
        topic["caption"] = shift_caption(offset).into();
        topic["caption_seq"] = self.lyrics.caption_seq.into();
        self.ctx.state("media.lyrics", topic);
        Ok(json!({}))
    }
}
