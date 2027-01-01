use std::path::PathBuf;

use serde_json::{Value, json};

use super::catalog::Source;
use super::choice::{Choice, Pick};
use super::events::{EventId, Group, KEY_PRESS, POINTER_CLICK, UnknownGroup};
use super::folder::Slot;
use super::preview::{Burst, Single};
use super::runner::{Runner, SettingsWrite};
use super::volumes;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::modules::clicks::Typing;
use crate::modules::theme::settings_file::{self, Entry, SOUND_PICKS, SOUNDS};

pub(super) enum Change {
    Reconcile,
    Asked(Cmd),
}

type Wanted = (Choice, Vec<SettingsWrite>, Option<Reply>);

fn event_arg(args: &Value) -> Result<EventId, CmdError> {
    args.get("event")
        .and_then(Value::as_str)
        .and_then(EventId::known)
        .ok_or_else(|| CmdError::bad_request("event: one of sounds.catalog's events".into()))
}

fn group_arg(args: &Value) -> Result<Group, CmdError> {
    let word = args
        .get("group")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let group: Result<Group, UnknownGroup> = word.parse();
    group.map_err(|unknown| CmdError::bad_request(unknown.to_string()))
}

fn level_arg(args: &Value) -> Result<f64, CmdError> {
    args.get("level")
        .and_then(Value::as_f64)
        .filter(|level| (0.0..=1.0).contains(level))
        .ok_or_else(|| CmdError::bad_request("level: a number from 0 to 1".into()))
}

fn typing_of(event: EventId) -> Option<Typing> {
    match event.as_str() {
        KEY_PRESS => Some(Typing::Keys),
        POINTER_CLICK => Some(Typing::Clicks),
        _ => None,
    }
}

fn picks_cleared(before: &Choice, after: &Choice) -> Vec<(String, Entry)> {
    before
        .picks
        .keys()
        .filter(|event| !after.picks.contains_key(event))
        .map(|event| (event.to_string(), Entry::Absent))
        .collect()
}

impl Runner {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "sounds.play" => {
                self.asked_to_play(&cmd.args);
                cmd.reply.ok(json!({}));
            }
            "sounds.ring" => {
                self.asked_to_ring(&cmd.args);
                cmd.reply.ok(json!({}));
            }
            "sounds.front" => self.front(&cmd.args),
            "sounds.clicks_started" => {
                self.forget_clicks_told();
                self.tell_clicks();
                cmd.reply.ok(json!({}));
            }
            "sounds.preview" => self.preview(cmd),
            "sounds.volume" => self.volume_set(cmd).await,
            "sounds.theme" | "sounds.pick" => match self.ctx.acting() {
                Ok(()) => {
                    self.waiting.push_back(Change::Asked(cmd));
                    self.start_next();
                }
                Err(refused) => cmd.reply.err(refused),
            },
            verb => {
                let error = CmdError::unknown(format!("no command {verb}"));
                cmd.reply.err(error);
            }
        }
    }

    fn asked_to_play(&mut self, args: &Value) {
        if let Some(file) = args.get("file").and_then(Value::as_str) {
            let file = PathBuf::from(file);
            if file.is_absolute() {
                self.play_file(&file);
            }
            return;
        }
        match event_arg(args) {
            Ok(event) => self.play(event),
            Err(error) => log::info!("sounds.play: {}", error.msg),
        }
    }

    fn asked_to_ring(&mut self, args: &Value) {
        let event = match event_arg(args) {
            Ok(event) => event,
            Err(error) => return log::info!("sounds.ring: {}", error.msg),
        };
        self.ctx
            .hub
            .tell("accessibility", "accessibility.ring", args.clone());
        if args["stop"] == true {
            self.player.ring_stopped(event);
        } else {
            self.ring(event);
        }
    }

    fn front(&mut self, args: &Value) {
        let words: Vec<&str> = args["words"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        match words.as_slice() {
            ["play", event] => self.asked_to_play(&json!({"event": event})),
            _ => log::info!("sounds: unknown front door words {words:?}"),
        }
    }

    fn preview_wanted(&self, args: &Value) -> Result<(EventId, Option<String>), CmdError> {
        let event = event_arg(args)?;
        let theme = match args.get("id") {
            None | Some(Value::Null) => self
                .effective
                .0
                .get(&event)
                .map(|chosen| chosen.theme.clone()),
            Some(Value::String(word)) => match Pick::from_word(word) {
                Pick::Theme(theme) => Some(theme),
                Pick::Silent => None,
            },
            Some(_) => {
                return Err(CmdError::bad_request(
                    "id: a theme id, \"none\" or null".into(),
                ));
            }
        };
        Ok((event, theme))
    }

    fn preview(&mut self, cmd: Cmd) {
        let (event, theme) = match self.preview_wanted(&cmd.args) {
            Ok(wanted) => wanted,
            Err(error) => return cmd.reply.err(error),
        };
        let Some(theme) = theme else {
            self.previews.superseded();
            return cmd.reply.ok(json!({}));
        };
        let label = Slot::Main(event).label(&theme);
        if let (Some(typing), Some(cuts)) = (typing_of(event), self.variants_of(event, &theme)) {
            let burst = Burst {
                typing,
                label,
                group: event.group(),
                cuts: self.with_applied_files(event, &theme, &cuts),
                cuts_in_the_pack: cuts,
            };
            if let Some((file, reply)) = self.previews.ask_burst(burst, cmd.reply) {
                self.previewed_now(&file, event, reply);
            }
            return;
        }
        let Some(source) = self.source_of(event, &theme) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("{theme} has no {event} sound")));
        };
        let remote = match source {
            Source::Installed(file) => return self.previewed_now(&file, event, cmd.reply),
            Source::Remote(remote) => remote,
        };
        if let Some(file) = self.applied_file(event, &theme) {
            return self.previewed_now(&file, event, cmd.reply);
        }
        let single = Single {
            remote,
            label,
            group: event.group(),
        };
        if let Some((file, reply)) = self.previews.ask(single, cmd.reply) {
            self.previewed_now(&file, event, reply);
        }
    }

    fn previewed_now(&mut self, file: &std::path::Path, event: EventId, reply: Reply) {
        self.previews.superseded();
        self.player.preview(file, self.volumes.of(event.group()));
        reply.ok(json!({}));
    }

    async fn volume_set(&mut self, cmd: Cmd) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let group = match group_arg(&cmd.args) {
            Ok(group) => group,
            Err(error) => return cmd.reply.err(error),
        };
        let level = match level_arg(&cmd.args) {
            Ok(level) => level,
            Err(error) => return cmd.reply.err(error),
        };
        let written = tokio::task::spawn_blocking(move || {
            settings_file::update_table(
                &settings_file::settings_path(),
                SOUNDS,
                &[(volumes::settings_key(group), Entry::Number(level))],
            )
        })
        .await;
        match written {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return cmd.reply.err(CmdError::new("failed", error.to_string())),
            Err(error) => return cmd.reply.err(CmdError::new("failed", error.to_string())),
        }
        self.volumes.set(group, level);
        self.publish();
        self.tell_clicks();
        cmd.reply.ok(json!({}));
    }

    pub(super) fn wanted(&self, change: Change) -> Result<Wanted, (CmdError, Reply)> {
        let cmd = match change {
            Change::Reconcile => return Ok((self.choice.clone(), Vec::new(), None)),
            Change::Asked(cmd) => cmd,
        };
        let asked = if cmd.verb == "sounds.theme" {
            self.theme_wanted(&cmd.args)
        } else {
            self.pick_wanted(&cmd.args)
        };
        match asked {
            Ok((choice, writes)) => Ok((choice, writes, Some(cmd.reply))),
            Err(error) => Err((error, cmd.reply)),
        }
    }

    fn known_theme<'args>(&self, args: &'args Value) -> Result<&'args str, CmdError> {
        let theme = args
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request("id: a theme id from sounds.catalog".into()))?;
        if !self.catalog.has(theme) {
            return Err(CmdError::not_found(format!("no sound theme {theme}")));
        }
        Ok(theme)
    }

    fn theme_wanted(&self, args: &Value) -> Result<(Choice, Vec<SettingsWrite>), CmdError> {
        let theme = self.known_theme(args)?;
        let choice = self.choice.with_theme(theme);
        let mut writes = vec![SettingsWrite {
            table: SOUNDS,
            entries: vec![("theme".into(), Entry::Text(theme.into()))],
        }];
        let cleared = picks_cleared(&self.choice, &choice);
        if !cleared.is_empty() {
            writes.push(SettingsWrite {
                table: SOUND_PICKS,
                entries: cleared,
            });
        }
        Ok((choice, writes))
    }

    fn pick_wanted(&self, args: &Value) -> Result<(Choice, Vec<SettingsWrite>), CmdError> {
        let event = event_arg(args)?;
        let pick = match args.get("id") {
            None | Some(Value::Null) => None,
            Some(Value::String(word)) => Some(Pick::from_word(word)),
            Some(_) => {
                return Err(CmdError::bad_request(
                    "id: a theme id, \"none\" or null".into(),
                ));
            }
        };
        if let Some(Pick::Theme(_)) = &pick {
            self.known_theme(args)?;
        }
        let entry = pick
            .as_ref()
            .map_or(Entry::Absent, |pick| Entry::Text(pick.as_word().into()));
        let writes = vec![SettingsWrite {
            table: SOUND_PICKS,
            entries: vec![(event.to_string(), entry)],
        }];
        Ok((self.choice.with_pick(event, pick), writes))
    }
}
