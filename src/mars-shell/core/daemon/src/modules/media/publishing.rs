use serde_json::Value;

use super::cover::Wanted;
use super::hidden::{self, Endpoint, HiddenSource};
use super::mpris;
use super::players::{Player, Reading, Status, Track};
use super::sent_position::{Rate, SentPosition};
use super::text;
use super::view;
use super::watcher::Watcher;
use crate::util::now_s;

impl Watcher {
    async fn tabs(&mut self, hidden: &[HiddenSource]) -> Vec<view::Tab> {
        let shown = self.players.shown();
        let mut tabs = Vec::new();
        for player in &shown {
            let identity = self.identity(&player.instance).await;
            let on = self
                .players
                .track(&player.instance)
                .map(|t| text::display_names(&t.names()).title)
                .unwrap_or_default();
            tabs.push(view::Tab {
                id: player.instance.clone(),
                identity,
                on,
                hidden_of: None,
            });
            tabs.extend(hidden_tabs(hidden, |owner| owner == player.instance));
        }
        tabs.extend(hidden_tabs(hidden, |owner| {
            !shown.iter().any(|p| p.instance == owner)
        }));
        tabs
    }

    pub(super) async fn hidden_sources(&mut self) -> Vec<HiddenSource> {
        if self.streams.items.is_empty() {
            return Vec::new();
        }
        let all: Vec<Player> = self.players.all().into_iter().cloned().collect();
        let mut endpoints = Vec::new();
        for player in all {
            let pid = self.pids.pid(&self.conn, &player.instance).await;
            let identity = self.identity(&player.instance).await;
            let showable = self.players.showable(&player.instance);
            let title = self
                .players
                .track(&player.instance)
                .map(|t| t.title)
                .unwrap_or_default();
            endpoints.push(Endpoint {
                playing: player.status == Status::Playing,
                instance: player.instance,
                identity,
                pid,
                showable,
                title,
            });
        }
        hidden::hidden(&endpoints, &self.streams.items, hidden::parent_in_proc)
    }

    fn peeked(&mut self, hidden: &[HiddenSource], player_shown: bool) -> Option<HiddenSource> {
        let asked = self
            .peek
            .as_ref()
            .and_then(|key| hidden.iter().find(|h| h.key == *key));
        let peeked = asked
            .or_else(|| hidden.first().filter(|_| !player_shown))
            .cloned();
        self.peek = peeked.as_ref().map(|h| h.key.clone());
        peeked
    }

    pub(super) async fn publish(&mut self) {
        let hidden = self.hidden_sources().await;
        let current = self.players.current();
        self.music_wallpaper_ends_with(current.as_ref());
        let peeked = self.peeked(&hidden, current.is_some());
        let active = match (&peeked, &current) {
            (Some(source), _) => source.key.clone(),
            (None, Some(player)) => player.instance.clone(),
            (None, None) => String::new(),
        };
        let tabs = self.tabs(&hidden).await;
        self.ctx
            .list("media.players", view::players(&tabs, &active));
        let now = if let Some(player) = current {
            self.player_now(&player).await
        } else {
            self.sent = None;
            self.lyrics_for(None, false);
            view::now(None, None, 0)
        };
        let mut now = match &peeked {
            Some(source) => view::peeked(now, source),
            None => now,
        };
        now["music_wallpaper"] = Value::Bool(self.music_wallpaper.is_some());
        now["any_playing"] = Value::Bool(self.players.any_playing());
        self.ctx.state("media.now", now);
    }

    async fn player_now(&mut self, player: &Player) -> Value {
        let track = self
            .players
            .track(&player.instance)
            .expect("a shown player has a track");
        let now = now_s();
        if self.players.would_ask(&player.instance, now) {
            let asked = self.asked_position(&player.instance).await;
            self.players
                .position(&player.instance, Reading::Asked(asked), now);
        }
        let position = self
            .players
            .position(&player.instance, Reading::Estimate, now);
        let sent = self.position_to_send(player, &track, position, now);
        let identity = self.identity(&player.instance).await;
        let wanted = if self.surfaces.following() {
            Wanted::Download
        } else {
            Wanted::CachedOnly
        };
        let cover = self.covers.shown(&track.key(), &track.art, wanted);
        let now = view::now(
            Some(view::Shown {
                player,
                track: &track,
                identity: &identity,
                cover: &cover,
            }),
            sent.position,
            whole_ms(sent.at),
        );
        self.sent = Some(sent);
        self.lyrics_for(Some(&track), player.status == Status::Playing);
        now
    }

    fn position_to_send(
        &mut self,
        player: &Player,
        track: &Track,
        position: Option<f64>,
        now: f64,
    ) -> SentPosition {
        let fresh = SentPosition {
            player: player.instance.clone(),
            track: track.key(),
            position,
            at: now,
            rate: Rate::of(player.status),
        };
        match self.sent.take() {
            Some(sent) if sent.still_holds_for(&fresh) => sent,
            _ => fresh,
        }
    }

    async fn identity(&mut self, instance: &str) -> String {
        if let Some(identity) = self.identities.get(instance) {
            return identity.clone();
        }
        let asked = mpris::own_identity(&self.conn, instance);
        let answer = self.silent.answer(instance, asked).await;
        let has_answered = answer.is_some();
        let identity = mpris::shown_identity(instance, answer.flatten());
        if has_answered {
            self.identities
                .insert(instance.to_string(), identity.clone());
        }
        identity
    }
}

fn hidden_tabs<'h>(
    hidden: &'h [HiddenSource],
    owned_by: impl Fn(&str) -> bool + 'h,
) -> impl Iterator<Item = view::Tab> + 'h {
    hidden
        .iter()
        .filter(move |h| owned_by(&h.owner))
        .map(|h| view::Tab {
            id: h.key.clone(),
            identity: h.app.clone(),
            on: h.title.clone(),
            hidden_of: Some(h.owner.clone()),
        })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "truncated as before, and any wall clock in ms fits an i64"
)]
fn whole_ms(seconds: f64) -> i64 {
    (seconds * 1000.0).trunc() as i64
}
