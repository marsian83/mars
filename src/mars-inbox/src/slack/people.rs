//! The workspace's people, fetched as they are needed (never the whole list): a batch of up
//! to 100 at a time from Slack's edge cache, else `users.info`; kept in `people.json` and the
//! store, asked again after 6 hours or when Slack says someone changed. Pictures (72 px) are
//! fetched once each when first shown.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Sl;
use super::api::Unavailable;

/// How long what we know of someone is trusted (s).
const FRESH_FOR: i64 = 6 * 3600;
const BATCH: usize = 100;
const PICTURE_BYTES: u64 = 2 << 20;
/// Pictures fetched at once, at most (a long list asks for many together).
static FETCHING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    /// Their display name, else their full name.
    pub name: String,
    pub real: String,
    /// Their 72 px picture's address.
    pub image: String,
    /// Their workspace (another one's: Slack Connect).
    pub team: String,
    pub bot: bool,
    pub deleted: bool,
    /// When this was fetched (s).
    pub at: i64,
    /// Their custom status: its emoji as Slack names it (":palm_tree:"), its words, and when
    /// it clears (s; 0 never).
    pub status_emoji: String,
    pub status_text: String,
    pub status_until: i64,
    /// In a huddle, until then (s; 0 not said).
    pub huddling: bool,
    pub huddle_until: i64,
}

impl Person {
    /// "Alice" of "Alice Smith".
    pub fn first_name(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or(&self.name)
    }

    /// What of them shows as their availability (beside whether they're active or paused).
    fn shown_as_available(&self) -> (&str, &str, i64, bool, i64) {
        (
            &self.status_emoji,
            &self.status_text,
            self.status_until,
            self.huddling,
            self.huddle_until,
        )
    }
}

/// Someone as Slack's user object tells: (id, what we keep).
pub fn person_of(user: &Value, now: i64) -> Option<(String, Person)> {
    let id = user.get("id").and_then(Value::as_str)?.to_string();
    let profile = user.get("profile");
    let text = |from: Option<&Value>, key: &str| {
        from.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    let real = [text(profile, "real_name"), text(Some(user), "real_name")]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    let name = [
        text(profile, "display_name"),
        real.clone(),
        text(Some(user), "name"),
    ]
    .into_iter()
    .find(|n| !n.is_empty())
    .unwrap_or_else(|| id.clone());
    let team = text(Some(user), "team_id");
    let image = image_of(&id, &team, profile);
    let time = |from: Option<&Value>, key: &str| {
        from.and_then(|v| v.get(key))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    let huddle_state = [
        text(profile, "huddle_state"),
        text(Some(user), "huddle_state"),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    let huddle_until = time(profile, "huddle_state_expiration_ts")
        .max(time(Some(user), "huddle_state_expiration_ts"));
    Some((
        id,
        Person {
            name,
            real,
            image,
            team,
            bot: user.get("is_bot").and_then(Value::as_bool).unwrap_or(false),
            deleted: user
                .get("deleted")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            at: now,
            status_emoji: text(profile, "status_emoji"),
            status_text: text(profile, "status_text"),
            status_until: time(profile, "status_expiration"),
            huddling: huddle_state == "in_a_huddle",
            huddle_until,
        },
    ))
}

/// Their 72 px picture's address. The edge cache's users carry no image fields, only the
/// picture's hash, which names it on Slack's avatar host (a default picture as well, without
/// the redirect its gravatar address answers with).
fn image_of(id: &str, team: &str, profile: Option<&Value>) -> String {
    let text = |key: &str| {
        profile
            .and_then(|p| p.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let team = [text("team"), team]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let hash = text("avatar_hash");
    if !hash.is_empty() && !team.is_empty() {
        return format!("https://ca.slack-edge.com/{team}-{id}-{hash}-72");
    }
    ["image_72", "image_48", "image_192"]
        .iter()
        .map(|key| text(key))
        .find(|url| !url.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Someone as an event's user object tells, over what was known of them: what it leaves out
/// (an event may carry only part of a user) stays as it was.
pub fn merged(was: &Person, user: &Value, told: Person) -> Person {
    let profile = user.get("profile");
    let said = |from: Option<&Value>, key: &str| {
        from.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    let has = |from: Option<&Value>, key: &str| from.and_then(|v| v.get(key)).is_some();
    let named = said(profile, "display_name")
        || said(profile, "real_name")
        || said(Some(user), "real_name")
        || said(Some(user), "name");
    let keep = |told: String, was: &String| if told.is_empty() { was.clone() } else { told };
    let status = has(profile, "status_text") || has(profile, "status_emoji");
    let huddle = has(profile, "huddle_state") || has(Some(user), "huddle_state");
    Person {
        name: if named { told.name } else { was.name.clone() },
        real: keep(told.real, &was.real),
        image: keep(told.image, &was.image),
        team: keep(told.team, &was.team),
        bot: if has(Some(user), "is_bot") {
            told.bot
        } else {
            was.bot
        },
        deleted: if has(Some(user), "deleted") {
            told.deleted
        } else {
            was.deleted
        },
        at: if named { told.at } else { was.at },
        status_emoji: if status {
            told.status_emoji
        } else {
            was.status_emoji.clone()
        },
        status_text: if status {
            told.status_text
        } else {
            was.status_text.clone()
        },
        status_until: if status {
            told.status_until
        } else {
            was.status_until
        },
        huddling: if huddle { told.huddling } else { was.huddling },
        huddle_until: if huddle {
            told.huddle_until
        } else {
            was.huddle_until
        },
    }
}

pub struct People {
    known: Mutex<HashMap<String, Person>>,
    file: PathBuf,
    /// Asked for already this run (and not answered, or failed): not asked again soon.
    asked: Mutex<HashSet<String>>,
    pictures_asked: Mutex<HashSet<String>>,
}

impl People {
    /// Those kept without a picture are asked about again once.
    pub fn load(file: &Path) -> Self {
        let mut known: HashMap<String, Person> = std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for person in known.values_mut().filter(|p| p.image.is_empty()) {
            person.at = 0;
        }
        Self {
            known: Mutex::new(known),
            file: file.to_path_buf(),
            asked: Mutex::default(),
            pictures_asked: Mutex::default(),
        }
    }

    fn save(&self) {
        let text = serde_json::to_string(&*self.known.lock().unwrap()).unwrap_or_default();
        let part = self.file.with_extension("part");
        if let Err(e) =
            std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, &self.file))
        {
            warn!("keeping people: {e}");
        }
    }

    pub fn get(&self, id: &str) -> Option<Person> {
        self.known.lock().unwrap().get(id).cloned()
    }

    pub fn name(&self, id: &str) -> Option<String> {
        self.known.lock().unwrap().get(id).map(|p| p.name.clone())
    }

    /// Those of `ids` not known, or known too long ago, and not being asked about.
    fn wanted(&self, ids: &[String], now: i64) -> Vec<String> {
        let known = self.known.lock().unwrap();
        let mut asked = self.asked.lock().unwrap();
        let mut wanted = Vec::new();
        for id in ids {
            let fresh = known.get(id).is_some_and(|p| now - p.at < FRESH_FOR);
            if !fresh && !id.is_empty() && !wanted.contains(id) && asked.insert(id.clone()) {
                wanted.push(id.clone());
            }
        }
        wanted
    }

    /// Asked about, and no answer came for them: they may be asked about again.
    fn unask(&self, ids: &[String]) {
        let mut asked = self.asked.lock().unwrap();
        for id in ids {
            asked.remove(id);
        }
    }

    /// Someone isn't fresh any more (Slack said they changed).
    pub fn stale(&self, id: &str) {
        if let Some(person) = self.known.lock().unwrap().get_mut(id) {
            person.at = 0;
        }
        self.asked.lock().unwrap().remove(id);
    }

    pub fn wipe(&self) {
        self.known.lock().unwrap().clear();
        self.save();
    }

    /// Someone's custom status, as set here.
    pub fn set_status(&self, id: &str, emoji: &str, text: &str, until: i64) {
        if let Some(person) = self.known.lock().unwrap().get_mut(id) {
            person.status_emoji = emoji.to_string();
            person.status_text = text.to_string();
            person.status_until = until;
        }
        self.save();
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Fetches whoever of `ids` isn't known (or is stale), and names them wherever they show.
pub async fn want(sl: &Arc<Sl>, ids: Vec<String>) {
    let wanted = sl.people.wanted(&ids, now());
    for batch in wanted.chunks(BATCH) {
        match fetch(sl, batch).await {
            Ok(users) => {
                let got: Vec<(String, Person)> = users
                    .iter()
                    .filter_map(|user| person_of(user, now()))
                    .collect();
                let missing: Vec<String> = batch
                    .iter()
                    .filter(|id| !got.iter().any(|(got, _)| got == *id))
                    .cloned()
                    .collect();
                sl.people.unask(&missing);
                for (id, person) in got {
                    learn(sl, &id, person).await;
                }
                sl.people.save();
            }
            Err(e) => {
                sl.people.unask(batch);
                warn!("fetching {} people: {e:#}", batch.len());
            }
        }
    }
}

/// Slack's user objects for `ids`: from the edge cache when it answers, else `users.info`.
async fn fetch(sl: &Sl, ids: &[String]) -> Result<Vec<Value>> {
    let api = sl.api()?;
    let updated: serde_json::Map<String, Value> =
        ids.iter().map(|id| (id.clone(), json!(0))).collect();
    let body = json!({"check_interaction": true, "include_profile_only_users": true, "updated_ids": updated});
    match api.edge("users/info", body).await {
        Ok(answer) => {
            if let Some(results) = answer.get("results").and_then(Value::as_array) {
                return Ok(results.clone());
            }
        }
        Err(e) if e.is::<Unavailable>() => {}
        Err(e) => debug!("edge users/info: {e:#}"),
    }
    let joined = ids.join(",");
    let answer = api
        .call(
            "users.info",
            &[("users", &joined), ("include_locale", "false")],
        )
        .await?;
    if let Some(users) = answer.get("users").and_then(Value::as_array) {
        return Ok(users.clone());
    }
    Ok(answer.get("user").into_iter().cloned().collect())
}

/// What Slack told of someone, now known here: their name in the store, on their DM, and
/// on the group DMs they're in.
pub async fn learn(sl: &Arc<Sl>, id: &str, person: Person) {
    let renamed = sl
        .people
        .get(id)
        .is_none_or(|was| was.name != person.name || was.image != person.image);
    let available = sl
        .people
        .get(id)
        .is_none_or(|was| was.shown_as_available() != person.shown_as_available());
    if let Some(was) = sl.people.get(id)
        && was.image != person.image
    {
        let _ = std::fs::remove_file(picture_file(&sl.pictures, id));
        sl.people.pictures_asked.lock().unwrap().remove(id);
    }
    if let Err(e) = sl.store.set_person(id, Some(&person.name), None) {
        warn!("naming {id}: {e}");
    }
    sl.people
        .known
        .lock()
        .unwrap()
        .insert(id.to_string(), person.clone());
    sl.people.asked.lock().unwrap().remove(id);
    if available {
        super::availability::changed(sl, id).await;
    }
    if !renamed {
        return;
    }
    for chat in sl.chats_with_person(id) {
        let _ = sl.store.set_person(&chat, Some(&person.name), None);
        sl.chat_changed(&chat).await;
    }
    for chat in sl.group_dms_with(id) {
        super::sync::name_group_dm(sl, &chat);
        sl.chat_changed(&chat).await;
    }
}

fn picture_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.jpg"))
}

/// Someone's picture as a file, or "" (fetched in the background the first time it's
/// asked for; their chat is announced again once it's here).
pub fn picture(sl: &Sl, id: &str) -> String {
    let file = picture_file(&sl.pictures, id);
    if let Some(cached) = super::cached(&file) {
        return cached;
    }
    let Some(url) = sl
        .people
        .get(id)
        .map(|p| p.image)
        .filter(|url| !url.is_empty())
    else {
        return String::new();
    };
    if !sl
        .people
        .pictures_asked
        .lock()
        .unwrap()
        .insert(id.to_string())
    {
        return String::new();
    }
    let Ok(sl) = sl.arc() else {
        return String::new();
    };
    let id = id.to_string();
    tokio::spawn(async move {
        let Ok(_turn) = FETCHING.acquire().await else {
            return;
        };
        match super::api::fetch_public(&url, &sl.ua, PICTURE_BYTES).await {
            Ok(bytes) => {
                let part = file.with_extension("part");
                if std::fs::write(&part, bytes)
                    .and_then(|()| std::fs::rename(&part, &file))
                    .is_ok()
                {
                    for chat in sl.chats_with_person(&id) {
                        sl.chat_changed(&chat).await;
                    }
                    if id == sl.me_id() {
                        super::availability::changed(&sl, &id).await;
                    }
                }
            }
            Err(e) => debug!("{id}'s picture: {e:#}"),
        }
    });
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_named_by_its_hash_on_slacks_avatar_host() {
        let edge = json!({"id": "U1", "team_id": "T1", "profile": {"real_name": "Alice", "avatar_hash": "g4ff5", "team": "T1"}});
        assert_eq!(
            person_of(&edge, 0).unwrap().1.image,
            "https://ca.slack-edge.com/T1-U1-g4ff5-72"
        );
        let guest =
            json!({"id": "U2", "team_id": "T1", "profile": {"avatar_hash": "abc", "team": "T9"}});
        assert_eq!(
            person_of(&guest, 0).unwrap().1.image,
            "https://ca.slack-edge.com/T9-U2-abc-72",
            "a Slack Connect guest's own workspace"
        );
        let hashless = json!({"id": "B1", "profile": {"image_72": "https://a/72.jpg"}});
        assert_eq!(person_of(&hashless, 0).unwrap().1.image, "https://a/72.jpg");
    }

    #[test]
    fn people_kept_without_a_picture_are_asked_about_once_more() {
        let file =
            std::env::temp_dir().join(format!("mars-inbox-bare-{}.json", std::process::id()));
        let people = People::load(&file);
        people.known.lock().unwrap().insert(
            "U1".into(),
            Person {
                name: "Alice".into(),
                image: "https://a/72.jpg".into(),
                at: 100,
                ..Person::default()
            },
        );
        people.known.lock().unwrap().insert(
            "U2".into(),
            Person {
                name: "Bob".into(),
                at: 100,
                ..Person::default()
            },
        );
        people.save();
        let people = People::load(&file);
        let ids: Vec<String> = ["U1", "U2"].iter().map(|s| s.to_string()).collect();
        let now = 100 + FRESH_FOR - 1;
        assert_eq!(people.wanted(&ids, now), ["U2"]);
        assert!(people.wanted(&ids, now).is_empty(), "asked already");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_users_name_is_their_display_name_else_their_full_name() {
        let user = json!({"id": "U1", "name": "alice.smith", "team_id": "T1", "real_name": "Alice Smith",
                          "profile": {"display_name": "Alice", "real_name": "Alice Smith", "image_72": "https://a/72.jpg"}});
        let (id, person) = person_of(&user, 5).unwrap();
        assert_eq!(
            (id.as_str(), person.name.as_str(), person.real.as_str()),
            ("U1", "Alice", "Alice Smith")
        );
        assert_eq!(
            (person.image.as_str(), person.team.as_str(), person.at),
            ("https://a/72.jpg", "T1", 5)
        );
        let user = json!({"id": "U2", "name": "frank", "profile": {"display_name": "", "real_name": "Frank Brown"}});
        let (_, person) = person_of(&user, 0).unwrap();
        assert_eq!(
            (person.name.as_str(), person.first_name()),
            ("Frank Brown", "Frank")
        );
        let bot = json!({"id": "B1", "name": "deploybot", "is_bot": true, "profile": {}});
        let (_, person) = person_of(&bot, 0).unwrap();
        assert_eq!((person.name.as_str(), person.bot), ("deploybot", true));
        assert!(person_of(&json!({"name": "x"}), 0).is_none());
    }

    #[test]
    fn a_partial_user_changes_only_what_it_tells() {
        let was = Person {
            name: "Alice".into(),
            real: "Alice Smith".into(),
            image: "https://a/72.jpg".into(),
            team: "T1".into(),
            at: 7,
            status_text: "Lunch".into(),
            status_emoji: ":taco:".into(),
            ..Person::default()
        };
        let huddle = json!({"id": "U1", "profile": {"huddle_state": "in_a_huddle"}});
        let (_, told) = person_of(&huddle, 9).unwrap();
        let now = merged(&was, &huddle, told);
        assert_eq!(
            (
                now.name.as_str(),
                now.image.as_str(),
                now.at,
                now.status_text.as_str()
            ),
            ("Alice", "https://a/72.jpg", 7, "Lunch")
        );
        assert!(now.huddling);
        let status = json!({"id": "U1", "profile": {"status_text": "", "status_emoji": ""}});
        let (_, told) = person_of(&status, 9).unwrap();
        let now = merged(&now, &status, told);
        assert_eq!(
            (
                now.status_text.as_str(),
                now.status_emoji.as_str(),
                now.huddling
            ),
            ("", "", true)
        );
        let whole = json!({"id": "U1", "name": "alice", "profile": {"display_name": "Alice S", "image_72": "https://a/new.jpg"}});
        let (_, told) = person_of(&whole, 9).unwrap();
        let now = merged(&now, &whole, told);
        assert_eq!(
            (now.name.as_str(), now.image.as_str(), now.at),
            ("Alice S", "https://a/new.jpg", 9)
        );
    }

    #[test]
    fn people_are_asked_for_once_until_stale() {
        let file =
            std::env::temp_dir().join(format!("mars-inbox-people-{}.json", std::process::id()));
        let people = People::load(&file);
        people.known.lock().unwrap().insert(
            "U1".into(),
            Person {
                name: "Alice".into(),
                at: 100,
                ..Person::default()
            },
        );
        let ids: Vec<String> = ["U1", "U2", "U2", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(people.wanted(&ids, 200), ["U2"]);
        assert!(people.wanted(&ids, 200).is_empty(), "asked already");
        assert_eq!(people.wanted(&ids, 100 + FRESH_FOR), ["U1"]);
        people.stale("U2");
        assert_eq!(people.wanted(&ids, 200), ["U2"]);
        people.unask(&["U2".to_string()]);
        assert_eq!(
            people.wanted(&ids, 200),
            ["U2"],
            "asked again once no answer came"
        );
        people.save();
        assert_eq!(People::load(&file).name("U1").as_deref(), Some("Alice"));
        let _ = std::fs::remove_file(&file);
    }
}
