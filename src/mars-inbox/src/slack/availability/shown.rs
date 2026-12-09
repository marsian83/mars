use crate::lock::lock;

use crate::bus::{Availability, Me};
use crate::slack::people::{self, Person};
use crate::slack::{Sl, emoji};

pub(super) fn emoji_shown(sl: &Sl, slack_name: &str) -> (String, String) {
    let name = slack_name.trim().trim_matches(':');
    if name.is_empty() {
        return (String::new(), String::new());
    }
    let custom = lock(&sl.custom).get(name).cloned();
    match custom {
        Some(emoji::Custom::Picture(_)) => (format!(":{name}:"), sl.emoji_file(name)),
        Some(emoji::Custom::Standard(character)) => (character.to_string(), String::new()),
        None => (
            emoji::character(name).map_or_else(|| format!(":{name}:"), str::to_string),
            String::new(),
        ),
    }
}

fn status_of(sl: &Sl, person: &Person, now: i64) -> (String, String, String, i64) {
    if person.status_until > 0 && person.status_until <= now {
        return Default::default();
    }
    let (emoji, file) = emoji_shown(sl, &person.status_emoji);
    (emoji, file, person.status_text.clone(), person.status_until)
}

pub(in crate::slack) fn of(sl: &Sl, id: &str, now: i64) -> Availability {
    let (presence, paused_until) = {
        let watched = lock(&sl.availability);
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

pub(in crate::slack) fn me(sl: &Sl, now: i64) -> Me {
    let id = sl.me_id();
    let seen = of(sl, &id, now);
    let (away_by_hand, paused_until) = {
        let watched = lock(&sl.availability);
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
