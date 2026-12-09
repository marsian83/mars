use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::mem;

use serde_json::{Map, Value};

use super::text;

mod clock;
mod files;
mod player;
mod track;

use clock::{Clock, SAMPLE_EVERY_SECS};
pub(super) use files::Files;
use files::{read_choice, write_shared_file};
pub(super) use player::{Arrival, Can, Player, Reading, Status};
pub(super) use track::{Track, track};
use track::{is_truthy, str_of};

const MICROS_PER_SECOND: f64 = 1e6;

pub(super) struct Players {
    pub files: Files,
    order: Vec<String>,
    by_instance: HashMap<String, Player>,
    pub chosen: String,
    started: HashMap<String, f64>,
    tracks: HashMap<String, Track>,
    known: Map<String, Value>,
    known_loaded: bool,
    clocks: Option<BTreeMap<String, Clock>>,
    resample: HashSet<String>,
}

impl Players {
    #[must_use]
    pub(super) fn new(files: Files) -> Players {
        let chosen = read_choice(&files);
        Players {
            files,
            order: Vec::new(),
            by_instance: HashMap::new(),
            chosen,
            started: HashMap::new(),
            tracks: HashMap::new(),
            known: Map::new(),
            known_loaded: false,
            clocks: None,
            resample: HashSet::new(),
        }
    }

    #[must_use]
    pub(super) fn all(&self) -> Vec<&Player> {
        self.order
            .iter()
            .filter_map(|i| self.by_instance.get(i))
            .collect()
    }

    #[must_use]
    pub(super) fn get(&self, instance: &str) -> Option<&Player> {
        self.by_instance.get(instance)
    }

    fn is_playing(&self, instance: &str) -> bool {
        self.get(instance)
            .is_some_and(|p| p.status == Status::Playing)
    }

    pub(super) fn start(&mut self, mut found: Vec<Player>, mono: f64) {
        found.sort_by(|a, b| a.instance.cmp(&b.instance));
        for player in found {
            self.manage(player, Arrival::AtStart, mono);
        }
    }

    pub(super) fn manage(&mut self, player: Player, arrival: Arrival, mono: f64) {
        let instance = player.instance.clone();
        let playing = player.status == Status::Playing;
        self.order.retain(|i| *i != instance);
        self.order.insert(0, instance.clone());
        self.by_instance.insert(instance.clone(), player);
        if playing {
            self.started.insert(instance.clone(), mono);
            if arrival == Arrival::WhileRunning {
                self.choose(&instance);
            }
        }
    }

    pub(super) fn vanished(&mut self, instance: &str) {
        self.order.retain(|i| i != instance);
        self.by_instance.remove(instance);
        self.started.remove(instance);
        self.tracks.remove(instance);
        self.resample.remove(instance);
        if self.known.remove(instance).is_some() {
            self.save_known();
        }
        let had_clock = self
            .clocks
            .as_mut()
            .is_some_and(|c| c.remove(instance).is_some());
        if had_clock {
            self.save_clock();
        }
    }

    pub(super) fn metadata(&mut self, instance: &str, meta: Map<String, Value>) {
        if let Some(p) = self.by_instance.get_mut(instance) {
            p.meta = meta;
        }
        self.tracks.remove(instance);
        self.resample.insert(instance.to_string());
    }

    pub(super) fn status(&mut self, instance: &str, status: Status, mono: f64) {
        if let Some(p) = self.by_instance.get_mut(instance) {
            p.status = status;
        }
        self.resample.insert(instance.to_string());
        if status == Status::Playing {
            self.started.insert(instance.to_string(), mono);
            self.choose(instance);
        }
    }

    pub(super) fn can(&mut self, instance: &str, can: Can) {
        if let Some(p) = self.by_instance.get_mut(instance) {
            p.can = can;
        }
    }

    pub(super) fn choice_file(&mut self) -> bool {
        let instance = read_choice(&self.files);
        if instance.is_empty()
            || instance == self.chosen
            || !self.shown().iter().any(|p| p.instance == instance)
        {
            return false;
        }
        self.chosen = instance;
        true
    }

    pub(super) fn pick(&mut self, instance: &str) -> bool {
        if !self.shown().iter().any(|p| p.instance == instance) {
            return false;
        }
        self.choose(instance);
        true
    }

    pub(super) fn seeked_to(&mut self, instance: &str, position: f64, now: f64) {
        if let Some(clock) = self.clocks().get_mut(instance) {
            clock.pos = position;
            clock.at = now;
            clock.ask_at = now + SAMPLE_EVERY_SECS;
        }
        self.save_clock();
    }

    pub(super) fn track(&mut self, instance: &str) -> Option<Track> {
        self.cached_track(instance).cloned()
    }

    fn cached_track(&mut self, instance: &str) -> Option<&Track> {
        if !self.tracks.contains_key(instance) {
            let fresh = track(&self.by_instance.get(instance)?.meta);
            let remembered = self.remembered(instance, fresh);
            self.tracks.insert(instance.to_string(), remembered);
        }
        self.tracks.get(instance)
    }

    fn load_known(&mut self) {
        let saved: Map<String, Value> = fs::read_to_string(&self.files.known)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        self.known = saved
            .into_iter()
            .filter(|(k, _)| self.by_instance.contains_key(k))
            .collect();
        self.known_loaded = true;
    }

    fn remembered(&mut self, instance: &str, mut info: Track) -> Track {
        let key = info.key();
        if !self.known_loaded {
            self.load_known();
        }
        let mut seen = self
            .known
            .get(instance)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if seen.get("key").and_then(Value::as_str) != Some(key.as_str()) {
            seen = Map::new();
            seen.insert("key".into(), key.into());
        }
        let before = seen.clone();
        if !info.art.is_empty() {
            seen.insert("art".into(), info.art.clone().into());
        } else if is_truthy(seen.get("art")) {
            info.art = str_of(seen.get("art"));
        }
        if info.length != 0.0 {
            seen.insert("length".into(), info.length.into());
        } else if is_truthy(seen.get("length")) {
            info.length = seen.get("length").and_then(Value::as_f64).unwrap_or(0.0);
        }
        if info.art.is_empty() {
            info.art = text::youtube_thumb(&info.url);
        }
        if seen != before || !self.known.contains_key(instance) {
            self.known.insert(instance.to_string(), Value::Object(seen));
            self.save_known();
        }
        info
    }

    fn save_known(&self) {
        match serde_json::to_string(&self.known) {
            Ok(text) => write_shared_file(&self.files.known, &text),
            Err(e) => log::warn!("media: the known players file: {e}"),
        }
    }

    pub(super) fn showable(&mut self, instance: &str) -> bool {
        let Some(p) = self.by_instance.get(instance) else {
            return false;
        };
        matches!(p.status, Status::Playing | Status::Paused)
            && self
                .cached_track(instance)
                .is_some_and(|t| !t.title.is_empty())
    }

    pub(super) fn shown(&mut self) -> Vec<Player> {
        let order = mem::take(&mut self.order);
        let keep: Vec<&String> = order.iter().filter(|i| self.showable(i)).collect();
        let shown = keep
            .into_iter()
            .filter_map(|i| self.by_instance.get(i).cloned())
            .collect();
        self.order = order;
        shown
    }

    fn most_recently_started(&self, players: &[Player]) -> Option<usize> {
        let rank = |p: &Player| {
            let started = self.started.get(&p.instance).copied().unwrap_or(0.0);
            (p.status == Status::Playing, started)
        };
        let mut best: Option<usize> = None;
        for (at, player) in players.iter().enumerate() {
            let ranks_higher = best.is_none_or(|b| {
                let (playing, started) = rank(player);
                let (best_playing, best_started) = rank(&players[b]);
                match playing.cmp(&best_playing) {
                    Ordering::Greater => true,
                    Ordering::Equal => started > best_started,
                    Ordering::Less => false,
                }
            });
            if ranks_higher {
                best = Some(at);
            }
        }
        best
    }

    pub(super) fn current(&mut self) -> Option<Player> {
        let mut players = self.shown();
        if let Some(at) = players.iter().position(|p| p.instance == self.chosen) {
            return Some(players.swap_remove(at));
        }
        let best = players.swap_remove(self.most_recently_started(&players)?);
        self.choose(&best.instance);
        Some(best)
    }

    fn choose(&mut self, instance: &str) {
        if instance == self.chosen {
            return;
        }
        self.chosen = instance.to_string();
        write_shared_file(&self.files.choice, instance);
    }

    fn clocks(&mut self) -> &mut BTreeMap<String, Clock> {
        let players = &self.by_instance;
        let file = &self.files.clock;
        self.clocks.get_or_insert_with(|| {
            let saved: Map<String, Value> = fs::read_to_string(file)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            saved
                .into_iter()
                .filter(|(instance, _)| players.contains_key(instance))
                .filter_map(|(instance, clock)| {
                    Some((instance, serde_json::from_value(clock).ok()?))
                })
                .collect()
        })
    }

    pub(super) fn save_clock(&self) {
        let none_yet = BTreeMap::new();
        let clocks = self.clocks.as_ref().unwrap_or(&none_yet);
        match serde_json::to_string(clocks) {
            Ok(text) => write_shared_file(&self.files.clock, &text),
            Err(e) => log::warn!("media: the clock file: {e}"),
        }
    }

    pub(super) fn would_ask(&mut self, instance: &str, now: f64) -> bool {
        let Some(info) = self.track(instance) else {
            return false;
        };
        let playing = self.is_playing(instance);
        !self
            .clocks()
            .get(instance)
            .is_some_and(|c| c.still_good(&info.key(), playing, now))
    }

    pub(super) fn position(&mut self, instance: &str, reading: Reading, now: f64) -> Option<f64> {
        let info = self.track(instance)?;
        let playing = self.is_playing(instance);
        let key = info.key();
        let clock = self.clocks().get(instance).cloned();
        let reported = match reading {
            Reading::Estimate => {
                if let Some(clock) = &clock
                    && clock.still_good(&key, playing, now)
                {
                    return clock.estimate(playing, info.length, now);
                }
                None
            }
            Reading::Asked(answer) => answer,
            Reading::Seeked(position) => Some(position),
        };
        let mut clock = clock
            .filter(|c| c.key == key)
            .unwrap_or_else(|| Clock::fresh(key, reported, playing, now));
        let position = clock.take_reading(reported, playing, info.length, now)?;
        self.clocks().insert(instance.to_string(), clock);
        Some(position)
    }

    pub(super) fn on_seeked(&mut self, instance: &str, position_us: i64, now: f64) {
        let reported = position_us as f64 / MICROS_PER_SECOND;
        self.position(instance, Reading::Seeked(reported), now);
        self.save_clock();
    }

    pub(super) fn take_resample(&mut self) -> Vec<String> {
        let due = self
            .order
            .iter()
            .filter(|i| self.resample.contains(*i))
            .cloned()
            .collect();
        self.resample.clear();
        due
    }
}
