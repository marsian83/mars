//! Who is active or away, whose notifications are paused, who is in a huddle, and custom
//! statuses, asked of Slack only while something of them is on screen. `presence_sub` names
//! exactly the people watched (Watch) and you, and only while Watch names anyone: it is sent
//! again on each connection, and with no one once nothing is watched. Pauses are asked with
//! `dnd.teamInfo` for the newly watched (at most 100 a call, again after half an hour at the
//! soonest, a while later after a failure); `dnd_updated_user` says what changes. Custom
//! statuses and huddles come with the people themselves (`users.info`, `user_change`,
//! `user_status_changed`, `user_huddle_changed`). A status, a pause or a huddle that runs out
//! is cleared here when its time comes, without asking.
//!
//! The shell hears of a change (the Availability signal) only while it watches anyone, and
//! only of the people watched and you. Someone no longer watched is forgotten (their
//! presence, what the shell was told), so watching them again starts afresh.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, info};
use serde_json::{Value, json};

use super::api::{Failed, is_code};
use super::people::Person;
use super::{Sl, emoji, now, people};
use crate::bus::{Availability, Me};

/// At most this many people are subscribed to at once (Slack's advice).
pub const MOST_SUBSCRIBED: usize = 500;
const DND_BATCH: usize = 100;
/// Someone's pause is asked about again only after this long.
const DND_FRESH_FOR: Duration = Duration::from_secs(1800);
/// After `dnd.teamInfo` failed (not refused), nobody's pause is asked for this long.
const DND_BACK_OFF: Duration = Duration::from_secs(300);
/// Slack's answers that mean `dnd.teamInfo` isn't for this session.
const DND_REFUSALS: [&str; 7] = [
    "not_allowed",
    "not_allowed_token_type",
    "missing_scope",
    "unknown_method",
    "team_is_restricted",
    "enterprise_is_restricted",
    "method_deprecated",
];

/// Someone's Do Not Disturb as Slack tells it: a schedule (from, to; while `enabled`) and a
/// snooze (until).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dnd {
    pub enabled: bool,
    pub from: i64,
    pub to: i64,
    pub snoozed_until: i64,
}

fn number(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
        .unwrap_or(0)
}

impl Dnd {
    /// Any of Slack's shapes: an entry of `dnd.teamInfo`, `dnd.info`, an event's `dnd_status`,
    /// what `dnd.setSnooze` answers.
    pub fn of(value: &Value) -> Dnd {
        let flag = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
        Dnd {
            enabled: flag("dnd_enabled"),
            from: number(value, "next_dnd_start_ts"),
            to: number(value, "next_dnd_end_ts"),
            snoozed_until: if flag("snooze_enabled") {
                number(value, "snooze_endtime")
            } else {
                0
            },
        }
    }

    /// When the pause going on now ends (s); 0 when there is none.
    pub fn paused_until(&self, now: i64) -> i64 {
        let snoozed = if self.snoozed_until > now {
            self.snoozed_until
        } else {
            0
        };
        let scheduled = if self.enabled && self.from <= now && now < self.to {
            self.to
        } else {
            0
        };
        snoozed.max(scheduled)
    }

    /// Paused by the schedule (not snoozed) right now.
    pub fn scheduled_now(&self, now: i64) -> bool {
        self.enabled && self.from <= now && now < self.to
    }

    fn next_change(&self, now: i64) -> Option<i64> {
        let schedule = if self.enabled {
            [self.from, self.to]
        } else {
            [0, 0]
        };
        schedule
            .into_iter()
            .chain([self.snoozed_until])
            .filter(|at| *at > now)
            .min()
    }
}

/// What is known and watched of people's availability.
#[derive(Default)]
pub struct Watched {
    /// Whose availability is on screen, as the shell last said.
    people: Vec<String>,
    /// Whom `presence_sub` last named on this connection.
    subscribed: Vec<String>,
    presence: HashMap<String, String>,
    dnd: HashMap<String, Dnd>,
    dnd_asked: HashMap<String, Instant>,
    /// `dnd.teamInfo` isn't open to this workspace: not asked again this run.
    dnd_refused: bool,
    /// It wants the workspace named (`team_id`).
    dnd_with_team: bool,
    dnd_waits_until: Option<Instant>,
    /// You set yourself away (here, in the browser or on the phone); None until Slack said.
    away_by_hand: Option<bool>,
    /// What the shell was last told of each, and of you.
    told: HashMap<String, Availability>,
    told_me: Option<Me>,
    /// When each one's next change is due, where one is waited for.
    due: HashMap<String, i64>,
}

impl Watched {
    /// Whether you set yourself away; None while Slack hasn't said.
    pub fn away_by_hand(&self) -> Option<bool> {
        self.away_by_hand
    }

    /// Another workspace: nothing known of anyone (whom the shell watches stays).
    pub fn forget(&mut self) {
        *self = Watched {
            people: std::mem::take(&mut self.people),
            ..Watched::default()
        };
    }
}

/// A custom status's emoji as the shell shows it: a character, or ":name:" and its picture.
fn emoji_shown(sl: &Sl, slack_name: &str) -> (String, String) {
    let name = slack_name.trim().trim_matches(':');
    if name.is_empty() {
        return (String::new(), String::new());
    }
    let custom = sl.custom.lock().unwrap().get(name).cloned();
    match custom {
        Some(emoji::Custom::Picture(_)) => (format!(":{name}:"), sl.emoji_file(name)),
        Some(emoji::Custom::Standard(character)) => (character.to_string(), String::new()),
        None => (
            emoji::character(name).map_or_else(|| format!(":{name}:"), str::to_string),
            String::new(),
        ),
    }
}

/// Someone's custom status as it shows now: none once it has run out.
fn status_of(sl: &Sl, person: &Person, now: i64) -> (String, String, String, i64) {
    if person.status_until > 0 && person.status_until <= now {
        return Default::default();
    }
    let (emoji, file) = emoji_shown(sl, &person.status_emoji);
    (emoji, file, person.status_text.clone(), person.status_until)
}

/// What is known of someone now.
pub fn of(sl: &Sl, id: &str, now: i64) -> Availability {
    let (presence, paused_until) = {
        let watched = sl.availability.lock().unwrap();
        (
            watched.presence.get(id).cloned().unwrap_or_default(),
            watched.dnd.get(id).map_or(0, |dnd| dnd.paused_until(now)),
        )
    };
    let person = sl.people.get(id).unwrap_or_default();
    let (status_emoji, status_emoji_file, status_text, status_until) = status_of(sl, &person, now);
    Availability {
        presence,
        paused: paused_until > 0,
        huddling: person.huddling && (person.huddle_until == 0 || person.huddle_until > now),
        status_emoji,
        status_emoji_file,
        status_text,
        status_until,
    }
}

/// You, as the `Me` property says.
pub fn me(sl: &Sl, now: i64) -> Me {
    let id = sl.me_id();
    let seen = of(sl, &id, now);
    let (away_by_hand, paused_until) = {
        let watched = sl.availability.lock().unwrap();
        (
            watched.away_by_hand.unwrap_or(false),
            watched.dnd.get(&id).map_or(0, |dnd| dnd.paused_until(now)),
        )
    };
    Me {
        name: sl.person_name(&id),
        picture: people::picture(sl, &id),
        presence: if away_by_hand {
            "away".to_string()
        } else {
            seen.presence
        },
        away_by_hand,
        paused_until,
        emoji: seen.status_emoji,
        emoji_file: seen.status_emoji_file,
        text: seen.status_text,
        until: seen.status_until,
    }
}

/// Whom Slack is to tell of: the people watched and you; nobody while nothing is watched.
pub fn subscription(watched: &[String], me: &str) -> Vec<String> {
    if watched.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    watched
        .iter()
        .map(String::as_str)
        .chain([me])
        .filter(|id| id.starts_with(['U', 'W']) && seen.insert(*id))
        .take(MOST_SUBSCRIBED)
        .map(str::to_string)
        .collect()
}

/// Names exactly the people to hear of in `presence_sub`, when that changed (and the socket
/// is up); worked out and sent under one lock, so a Watch and a new connection at once can't
/// leave an old list standing.
fn subscribe_locked(sl: &Sl, known: &mut Watched, me: &str) {
    let ids = subscription(&known.people, me);
    if known.subscribed == ids {
        return;
    }
    if sl.send_frame(json!({"type": "presence_sub", "ids": ids})) {
        debug!("presence of {} people", ids.len());
        known.subscribed = ids;
    }
}

/// A new connection hears of nobody until told again; and whether you set yourself away is
/// asked again while it isn't known.
pub fn connected(sl: &Arc<Sl>) {
    let me = sl.me_id();
    let unknown = {
        let mut known = sl.availability.lock().unwrap();
        known.subscribed.clear();
        subscribe_locked(sl, &mut known, &me);
        known.away_by_hand.is_none()
    };
    if unknown {
        let sl = sl.clone();
        tokio::spawn(async move { super::me::load_presence(&sl).await });
    }
}

/// Whose availability is on screen now. The newly watched are asked about (their pause, and
/// who they are when not known yet).
pub fn watch(sl: &Arc<Sl>, people: &[String]) {
    let mut seen = HashSet::new();
    let wanted: Vec<String> = people
        .iter()
        .filter(|id| id.starts_with(['U', 'W']) && seen.insert(id.as_str()))
        .take(MOST_SUBSCRIBED)
        .cloned()
        .collect();
    let me = sl.me_id();
    let newly: Vec<String> = {
        let mut watched = sl.availability.lock().unwrap();
        if watched.people == wanted {
            return;
        }
        let newly: Vec<String> = wanted
            .iter()
            .filter(|id| !watched.people.contains(id))
            .cloned()
            .collect();
        let left: Vec<String> = watched
            .people
            .iter()
            .filter(|id| !wanted.contains(id))
            .cloned()
            .collect();
        for id in left.iter().chain(&newly) {
            watched.told.remove(id);
        }
        for id in left.iter().filter(|id| **id != me) {
            watched.presence.remove(id);
        }
        if wanted.is_empty() {
            watched.told.clear();
        }
        watched.people = wanted;
        subscribe_locked(sl, &mut watched, &me);
        newly
    };
    if newly.is_empty() {
        return;
    }
    let at = now();
    for id in &newly {
        wait_for_next(sl, id, at);
    }
    let sl = sl.clone();
    tokio::spawn(async move {
        people::want(&sl, newly.clone()).await;
        ask_dnd(&sl, newly).await;
    });
}

/// The pauses of those of `people` not asked about lately.
async fn ask_dnd(sl: &Arc<Sl>, people: Vec<String>) {
    let asking: Vec<String> = {
        let mut watched = sl.availability.lock().unwrap();
        if watched.dnd_refused
            || watched
                .dnd_waits_until
                .is_some_and(|until| until > Instant::now())
        {
            return;
        }
        let fresh = |at: &Instant| at.elapsed() < DND_FRESH_FOR;
        let asking: Vec<String> = people
            .into_iter()
            .filter(|id| !watched.dnd_asked.get(id).is_some_and(fresh))
            .collect();
        for id in &asking {
            watched.dnd_asked.insert(id.clone(), Instant::now());
        }
        asking
    };
    let Ok(api) = sl.api() else {
        unask(sl, &asking);
        return;
    };
    for (n, batch) in asking.chunks(DND_BATCH).enumerate() {
        let users = batch.join(",");
        let answer = loop {
            let with_team = sl.availability.lock().unwrap().dnd_with_team;
            let mut form = vec![("users", users.as_str())];
            if with_team {
                form.push(("team_id", api.team.as_str()));
            }
            match api.call("dnd.teamInfo", &form).await {
                Err(e) if is_code(&e, "missing_argument") && !with_team => {
                    debug!("dnd.teamInfo wants the workspace named");
                    sl.availability.lock().unwrap().dnd_with_team = true;
                }
                answer => break answer,
            }
        };
        match answer {
            Ok(answer) => {
                let Some(users) = answer.get("users").and_then(Value::as_object) else {
                    continue;
                };
                for (id, dnd) in users {
                    sl.availability
                        .lock()
                        .unwrap()
                        .dnd
                        .insert(id.clone(), Dnd::of(dnd));
                    changed(sl, id).await;
                }
            }
            Err(e) if e.is::<Failed>() && DND_REFUSALS.iter().any(|code| is_code(&e, code)) => {
                info!("dnd.teamInfo: {e:#}; not asked again");
                sl.availability.lock().unwrap().dnd_refused = true;
                return;
            }
            Err(e) => {
                debug!("dnd.teamInfo: {e:#}; waiting a while");
                unask(sl, &asking[n * DND_BATCH..]);
                sl.availability.lock().unwrap().dnd_waits_until =
                    Some(Instant::now() + DND_BACK_OFF);
                return;
            }
        }
    }
}

fn unask(sl: &Sl, ids: &[String]) {
    let mut watched = sl.availability.lock().unwrap();
    for id in ids {
        watched.dnd_asked.remove(id);
    }
}

/// Whether the shell hears of someone: while it watches anyone, the people watched and you.
fn told_of(sl: &Sl, id: &str, me: &str) -> bool {
    let watched = sl.availability.lock().unwrap();
    !watched.people.is_empty() && (id == me || watched.people.iter().any(|p| p == id))
}

/// Something of someone's availability may have changed: the shell is told when it did,
/// and the next change their times foretell is waited for.
pub async fn changed(sl: &Arc<Sl>, id: &str) {
    let at = now();
    let own = sl.me_id();
    let me_now = (id == own).then(|| me(sl, at));
    if let Some(me_now) = me_now {
        let changed = sl
            .availability
            .lock()
            .unwrap()
            .told_me
            .replace(me_now.clone())
            != Some(me_now);
        if changed && let Some(bus) = sl.bus.get() {
            bus.me_changed().await;
        }
    }
    if told_of(sl, id, &own) {
        let shown = of(sl, id, at);
        let changed = sl
            .availability
            .lock()
            .unwrap()
            .told
            .insert(id.to_string(), shown.clone())
            .as_ref()
            != Some(&shown);
        if changed && let Some(bus) = sl.bus.get() {
            bus.availability(id, shown).await;
        }
    }
    wait_for_next(sl, id, at);
}

/// The soonest of someone's times still to come: a status clearing, a pause starting or
/// ending, a huddle running out.
fn next_change(sl: &Sl, id: &str, now: i64) -> Option<i64> {
    let person = sl.people.get(id).unwrap_or_default();
    let dnd = sl
        .availability
        .lock()
        .unwrap()
        .dnd
        .get(id)
        .and_then(|dnd| dnd.next_change(now));
    [
        Some(person.status_until),
        person.huddling.then_some(person.huddle_until),
        dnd,
    ]
    .into_iter()
    .flatten()
    .filter(|at| *at > now)
    .min()
}

fn wait_for_next(sl: &Arc<Sl>, id: &str, now: i64) {
    let Some(next) = next_change(sl, id, now) else {
        return;
    };
    {
        let mut watched = sl.availability.lock().unwrap();
        if watched
            .due
            .get(id)
            .is_some_and(|due| *due <= next && *due > now)
        {
            return;
        }
        watched.due.insert(id.to_string(), next);
    }
    let (sl, id) = (sl.clone(), id.to_string());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs((next - now).max(0) as u64 + 1)).await;
        let due = {
            let mut watched = sl.availability.lock().unwrap();
            let due = watched.due.get(&id) == Some(&next);
            if due {
                watched.due.remove(&id);
            }
            due
        };
        if due {
            changed(&sl, &id).await;
        }
    });
}

/// `presence_change`: one person's (`user`) or, batched, several (`users`).
pub async fn on_presence(sl: &Arc<Sl>, event: &Value) {
    let presence = event
        .get("presence")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(presence, "active" | "away") {
        return;
    }
    let users: Vec<String> = match event.get("users").and_then(Value::as_array) {
        Some(users) => users
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        None => event
            .get("user")
            .and_then(Value::as_str)
            .map(str::to_string)
            .into_iter()
            .collect(),
    };
    for id in users {
        {
            let mut watched = sl.availability.lock().unwrap();
            if !watched.subscribed.contains(&id) {
                continue;
            }
            watched.presence.insert(id.clone(), presence.to_string());
        }
        changed(sl, &id).await;
    }
}

/// `manual_presence_change`: you set yourself away, or back, somewhere.
pub async fn on_manual_presence(sl: &Arc<Sl>, event: &Value) {
    let away = event.get("presence").and_then(Value::as_str) == Some("away");
    set_away_by_hand(sl, away);
    changed(sl, &sl.me_id()).await;
    if !away {
        super::activity::tickle(sl);
    }
}

/// You are away by hand, or no longer: either shows at once (Slack's presence, when it
/// comes, says otherwise if you're idle).
pub fn set_away_by_hand(sl: &Sl, away: bool) {
    let me = sl.me_id();
    let mut watched = sl.availability.lock().unwrap();
    watched.away_by_hand = Some(away);
    watched
        .presence
        .insert(me, if away { "away" } else { "active" }.to_string());
}

/// You are active or away (as Slack answered when asked).
pub fn set_own_presence(sl: &Sl, presence: &str) {
    if matches!(presence, "active" | "away") {
        let me = sl.me_id();
        sl.availability
            .lock()
            .unwrap()
            .presence
            .insert(me, presence.to_string());
    }
}

/// Someone's pause as Slack now tells it.
pub async fn set_dnd(sl: &Arc<Sl>, id: &str, dnd: Dnd) {
    sl.availability
        .lock()
        .unwrap()
        .dnd
        .insert(id.to_string(), dnd);
    changed(sl, id).await;
}

pub fn dnd_of(sl: &Sl, id: &str) -> Dnd {
    sl.availability
        .lock()
        .unwrap()
        .dnd
        .get(id)
        .cloned()
        .unwrap_or_default()
}

/// `dnd_updated` (yours) and `dnd_updated_user` (someone's).
pub async fn on_dnd(sl: &Arc<Sl>, event: &Value) {
    let Some(status) = event.get("dnd_status") else {
        return;
    };
    let id = event
        .get("user")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map_or_else(|| sl.me_id(), str::to_string);
    set_dnd(sl, &id, Dnd::of(status)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use tokio::sync::mpsc;

    fn slack() -> Arc<Sl> {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        sl.store.set_meta("me", "U_ME").unwrap();
        for (chat, person, ts) in [("D1", "U1", "100.000001"), ("D2", "U2", "200.000001")] {
            super::super::sync::describe(
                &sl,
                &json!({"id": chat, "is_im": true, "user": person, "created": 10}),
            )
            .unwrap();
            sl.store
                .set_last(chat, super::super::sync::seconds(ts), "hi")
                .unwrap();
        }
        sl
    }

    fn frames(sl: &Sl) -> mpsc::UnboundedReceiver<String> {
        let (tx, rx) = mpsc::unbounded_channel();
        *sl.outbox.lock().unwrap() = Some(tx);
        rx
    }

    fn sent(rx: &mut mpsc::UnboundedReceiver<String>) -> Vec<Value> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|text| serde_json::from_str(&text).ok())
            .collect()
    }

    #[test]
    fn a_pause_is_a_snooze_or_the_schedule_now() {
        let snoozed = Dnd::of(
            &json!({"dnd_enabled": true, "next_dnd_start_ts": 5000, "next_dnd_end_ts": 6000,
                                      "snooze_enabled": true, "snooze_endtime": 1500, "snooze_remaining": 500}),
        );
        assert_eq!(
            snoozed,
            Dnd {
                enabled: true,
                from: 5000,
                to: 6000,
                snoozed_until: 1500
            }
        );
        assert_eq!(
            (
                snoozed.paused_until(1000),
                snoozed.paused_until(2000),
                snoozed.paused_until(5500)
            ),
            (1500, 0, 6000)
        );
        assert_eq!(
            (
                snoozed.next_change(1000),
                snoozed.next_change(2000),
                snoozed.next_change(5500),
                snoozed.next_change(7000)
            ),
            (Some(1500), Some(5000), Some(6000), None)
        );
        assert!(snoozed.scheduled_now(5500) && !snoozed.scheduled_now(1000));
        let off = Dnd::of(
            &json!({"dnd_enabled": false, "next_dnd_start_ts": "5000", "next_dnd_end_ts": "6000", "snooze_enabled": false, "snooze_endtime": 1500}),
        );
        assert_eq!((off.paused_until(5500), off.next_change(0)), (0, None));
    }

    #[test]
    fn slack_hears_of_the_watched_and_you_only_while_anyone_is_watched() {
        assert!(subscription(&[], "U_ME").is_empty());
        let watched = [
            "U3".to_string(),
            "U9".to_string(),
            "U9".to_string(),
            "!here".to_string(),
        ];
        assert_eq!(subscription(&watched, "U_ME"), ["U3", "U9", "U_ME"]);
        let many: Vec<String> = (0..MOST_SUBSCRIBED + 50).map(|n| format!("U{n}")).collect();
        let named = subscription(&many, "U_ME");
        assert_eq!(
            (named.len(), named.last().map(String::as_str)),
            (MOST_SUBSCRIBED, Some("U499"))
        );
    }

    #[tokio::test]
    async fn presence_sub_follows_watch_and_each_connection() {
        let sl = slack();
        let mut rx = frames(&sl);
        connected(&sl);
        assert!(sent(&mut rx).is_empty(), "nobody until the shell watches");
        watch(&sl, &["U7".to_string()]);
        let frames = sent(&mut rx);
        assert_eq!(
            frames,
            [json!({"type": "presence_sub", "ids": ["U7", "U_ME"]})]
        );
        watch(&sl, &["U7".to_string()]);
        assert!(
            sent(&mut rx).is_empty(),
            "the same people again send nothing"
        );
        connected(&sl);
        assert_eq!(sent(&mut rx).len(), 1, "a new connection is told again");
        watch(&sl, &[]);
        assert_eq!(sent(&mut rx), [json!({"type": "presence_sub", "ids": []})]);
        connected(&sl);
        assert!(sent(&mut rx).is_empty());
    }

    #[tokio::test]
    async fn a_watch_and_a_new_connection_at_once_leave_no_old_list() {
        let sl = slack();
        let mut rx = frames(&sl);
        let people: Vec<String> = (0..300).map(|n| format!("U{n}")).collect();
        for _ in 0..50 {
            let (a, b) = (sl.clone(), sl.clone());
            let watching = people.clone();
            let one = std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    watch(&a, &watching);
                    watch(&a, &[]);
                });
            });
            let two = std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async { connected(&b) });
            });
            one.join().unwrap();
            two.join().unwrap();
            let last = sent(&mut rx).pop();
            assert!(
                last.is_none_or(|frame| frame["ids"] == json!([])),
                "the last word is nobody"
            );
        }
    }

    #[tokio::test]
    async fn someone_watched_again_starts_afresh() {
        let sl = slack();
        let _rx = frames(&sl);
        watch(&sl, &["U1".to_string(), "U5".to_string()]);
        on_presence(
            &sl,
            &json!({"type": "presence_change", "presence": "active", "users": ["U1", "U5"]}),
        )
        .await;
        watch(&sl, &["U1".to_string()]);
        assert_eq!(
            of(&sl, "U5", now()).presence,
            "",
            "someone no longer watched is forgotten"
        );
        assert!(!sl.availability.lock().unwrap().told.contains_key("U5"));
        on_presence(
            &sl,
            &json!({"type": "presence_change", "presence": "away", "user": "U5"}),
        )
        .await;
        assert_eq!(of(&sl, "U5", now()).presence, "", "nor heard of");
        let at = now();
        people::learn(
            &sl,
            "U5",
            Person {
                name: "Frank".into(),
                status_text: "Lunch".into(),
                status_until: at + 900,
                at,
                ..Person::default()
            },
        )
        .await;
        sl.availability.lock().unwrap().due.clear();
        watch(&sl, &["U1".to_string(), "U5".to_string()]);
        assert_eq!(
            sl.availability.lock().unwrap().due.get("U5"),
            Some(&(at + 900)),
            "a kept status's end is waited for"
        );
    }

    #[tokio::test]
    async fn presence_pauses_and_statuses_reach_the_shell_and_dm_rows() {
        let sl = slack();
        let _rx = frames(&sl);
        watch(&sl, &["U1".to_string()]);
        on_presence(
            &sl,
            &json!({"type": "presence_change", "presence": "active", "users": ["U1", "U2"]}),
        )
        .await;
        on_presence(
            &sl,
            &json!({"type": "presence_change", "presence": "away", "user": "U_ME"}),
        )
        .await;
        assert_eq!(of(&sl, "U1", now()).presence, "active");
        assert_eq!(
            of(&sl, "U2", now()).presence,
            "",
            "nobody not subscribed to"
        );
        let told = sl.availability.lock().unwrap().told.clone();
        assert!(
            told.contains_key("U1") && told.contains_key("U_ME") && !told.contains_key("U2"),
            "only the watched and you"
        );
        let at = now();
        on_dnd(&sl, &json!({"type": "dnd_updated_user", "user": "U1",
            "dnd_status": {"dnd_enabled": true, "next_dnd_start_ts": at - 60, "next_dnd_end_ts": at + 3600}})).await;
        let user = json!({"id": "U1", "name": "alice", "profile": {"display_name": "Alice", "status_emoji": ":palm_tree:",
            "status_text": "Away till Monday", "status_expiration": at + 600, "huddle_state": "in_a_huddle"}});
        let (id, person) = people::person_of(&user, at).unwrap();
        people::learn(&sl, &id, person).await;
        let shown = of(&sl, "U1", at);
        assert_eq!(
            shown,
            Availability {
                presence: "active".into(),
                paused: true,
                huddling: true,
                status_emoji: "🌴".into(),
                status_emoji_file: String::new(),
                status_text: "Away till Monday".into(),
                status_until: at + 600,
            }
        );
        assert_eq!(
            sl.availability.lock().unwrap().due.get("U1"),
            Some(&(at + 600))
        );
        let mut row = sl.store.chat("D1").unwrap().unwrap();
        crate::bus::Backend::dress_chat(&*sl, &mut row);
        assert_eq!(
            (
                row.presence.as_str(),
                row.paused,
                row.huddling,
                row.status_emoji.as_str()
            ),
            ("active", true, true, "🌴")
        );
        let mut channel = Default::default();
        crate::bus::Backend::dress_chat(&*sl, &mut channel);
        assert_eq!(channel, crate::store::Chat::default());
        // a status run out shows as none
        assert_eq!(of(&sl, "U1", at + 601).status_text, "");
        watch(&sl, &[]);
        assert!(sl.availability.lock().unwrap().told.is_empty());
        assert_eq!(
            of(&sl, "U1", at).presence,
            "",
            "presence isn't kept while nobody watches"
        );
    }

    #[tokio::test]
    async fn you_away_by_hand_paused_and_your_status() {
        let sl = slack();
        let at = now();
        set_own_presence(&sl, "active");
        on_manual_presence(
            &sl,
            &json!({"type": "manual_presence_change", "presence": "away"}),
        )
        .await;
        on_dnd(&sl, &json!({"type": "dnd_updated", "dnd_status": {"dnd_enabled": false, "snooze_enabled": true, "snooze_endtime": at + 1800}})).await;
        people::learn(
            &sl,
            "U_ME",
            Person {
                name: "Me".into(),
                status_emoji: ":house_with_garden:".into(),
                status_text: "Working remotely".into(),
                ..Person::default()
            },
        )
        .await;
        let me_now = me(&sl, at);
        assert_eq!(
            me_now,
            Me {
                name: "Me".into(),
                picture: String::new(),
                presence: "away".into(),
                away_by_hand: true,
                paused_until: at + 1800,
                emoji: "🏡".into(),
                emoji_file: String::new(),
                text: "Working remotely".into(),
                until: 0,
            }
        );
        assert_eq!(
            sl.availability.lock().unwrap().told_me.as_ref(),
            Some(&me_now)
        );
        on_manual_presence(
            &sl,
            &json!({"type": "manual_presence_change", "presence": "active"}),
        )
        .await;
        assert_eq!(
            (me(&sl, at).away_by_hand, me(&sl, at).presence.as_str()),
            (false, "active")
        );
        watch(&sl, &["U1".to_string()]);
        watch(&sl, &[]);
        assert_eq!(
            me(&sl, at).presence,
            "active",
            "yours is kept while nobody is watched"
        );
    }

    #[test]
    fn whether_you_set_yourself_away_is_unknown_until_slack_says() {
        let sl = slack();
        assert_eq!(sl.availability.lock().unwrap().away_by_hand(), None);
        assert!(!me(&sl, now()).away_by_hand);
        set_away_by_hand(&sl, false);
        assert_eq!(sl.availability.lock().unwrap().away_by_hand(), Some(false));
    }

    #[test]
    fn a_status_emoji_shows_as_its_character_or_the_workspaces_own() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        sl.custom.lock().unwrap().insert(
            "partyparrot".into(),
            emoji::Custom::Picture("https://e/p.gif".into()),
        );
        sl.custom
            .lock()
            .unwrap()
            .insert("yay".into(), emoji::Custom::Standard("🎉"));
        assert_eq!(emoji_shown(&sl, ":smile:").0, "😄");
        assert_eq!(emoji_shown(&sl, ":yay:").0, "🎉");
        assert_eq!(emoji_shown(&sl, ":unknown-thing:").0, ":unknown-thing:");
        assert_eq!(emoji_shown(&sl, ""), (String::new(), String::new()));
    }
}
