use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::slack) struct Person {
    pub name: String,
    pub real: String,
    pub image: String,
    pub team: String,
    pub bot: bool,
    pub deleted: bool,
    pub at: i64,
    pub status_emoji: String,
    pub status_text: String,
    pub status_until: i64,
    pub huddling: bool,
    pub huddle_until: i64,
}

impl Person {
    pub(in crate::slack) fn first_name(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or(&self.name)
    }

    pub(super) fn shown_as_available(&self) -> (&str, &str, i64, bool, i64) {
        (
            &self.status_emoji,
            &self.status_text,
            self.status_until,
            self.huddling,
            self.huddle_until,
        )
    }
}

fn trimmed_text(from: Option<&Value>, key: &str) -> String {
    from.and_then(|v| v.get(key))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

fn time_of(from: Option<&Value>, key: &str) -> i64 {
    from.and_then(|v| v.get(key))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

fn first_filled(texts: impl IntoIterator<Item = String>) -> Option<String> {
    texts.into_iter().find(|text| !text.is_empty())
}

pub(in crate::slack) fn is_person(id: &str) -> bool {
    id.starts_with(['U', 'W'])
}

pub(in crate::slack) fn person_of(user: &Value, now: i64) -> Option<(String, Person)> {
    let id = user.get("id").and_then(Value::as_str)?.to_string();
    let profile = user.get("profile");
    let real = first_filled([
        trimmed_text(profile, "real_name"),
        trimmed_text(Some(user), "real_name"),
    ])
    .unwrap_or_default();
    let name = first_filled([
        trimmed_text(profile, "display_name"),
        real.clone(),
        trimmed_text(Some(user), "name"),
    ])
    .unwrap_or_else(|| id.clone());
    let team = trimmed_text(Some(user), "team_id");
    let image = image_of(&id, &team, profile);
    let huddle_state = first_filled([
        trimmed_text(profile, "huddle_state"),
        trimmed_text(Some(user), "huddle_state"),
    ])
    .unwrap_or_default();
    let huddle_until = time_of(profile, "huddle_state_expiration_ts")
        .max(time_of(Some(user), "huddle_state_expiration_ts"));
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
            status_emoji: trimmed_text(profile, "status_emoji"),
            status_text: trimmed_text(profile, "status_text"),
            status_until: time_of(profile, "status_expiration"),
            huddling: huddle_state == "in_a_huddle",
            huddle_until,
        },
    ))
}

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

pub(in crate::slack) fn merged(was: &Person, user: &Value, told: Person) -> Person {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
