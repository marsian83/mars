use crate::lock::lock;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::warn;

use super::person::{Person, is_person};
use crate::asked::Asked;
use crate::clock::whole_secs;
use crate::file_name::write_whole;
use std::time::Duration;

pub(super) const FRESH_FOR: Duration = Duration::from_hours(6);

pub(in crate::slack) struct People {
    pub(super) known: Mutex<HashMap<String, Person>>,
    file: PathBuf,
    pub(super) asked: Mutex<HashSet<String>>,
    pub(super) pictures_asked: Asked,
}

impl People {
    pub(in crate::slack) fn load(file: &Path) -> Self {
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
            pictures_asked: Asked::default(),
        }
    }

    pub(super) fn save(&self) {
        let text = serde_json::to_string(&*lock(&self.known)).unwrap_or_default();
        if let Err(e) = write_whole(&self.file, text.as_bytes()) {
            warn!("keeping people: {e}");
        }
    }

    pub(in crate::slack) fn get(&self, id: &str) -> Option<Person> {
        lock(&self.known).get(id).cloned()
    }

    pub(in crate::slack) fn name(&self, id: &str) -> Option<String> {
        lock(&self.known).get(id).map(|p| p.name.clone())
    }

    pub(super) fn wanted(&self, ids: &[String], now: i64) -> Vec<String> {
        let known = lock(&self.known);
        let mut asked = lock(&self.asked);
        let mut wanted = Vec::new();
        for id in ids {
            let fresh = known
                .get(id)
                .is_some_and(|p| now - p.at < whole_secs(FRESH_FOR));
            if !fresh && is_person(id) && !wanted.contains(id) && asked.insert(id.clone()) {
                wanted.push(id.clone());
            }
        }
        wanted
    }

    pub(super) fn unask(&self, ids: &[String]) {
        let mut asked = lock(&self.asked);
        for id in ids {
            asked.remove(id);
        }
    }

    pub(in crate::slack) fn stale(&self, id: &str) {
        if let Some(person) = lock(&self.known).get_mut(id) {
            person.at = 0;
        }
        lock(&self.asked).remove(id);
    }

    pub(in crate::slack) fn wipe(&self) {
        lock(&self.known).clear();
        self.save();
    }

    pub(in crate::slack) fn set_status(&self, id: &str, emoji: &str, text: &str, until: i64) {
        if let Some(person) = lock(&self.known).get_mut(id) {
            person.status_emoji = emoji.to_string();
            person.status_text = text.to_string();
            person.status_until = until;
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let ids: Vec<String> = ["U1", "U2"].iter().map(ToString::to_string).collect();
        let now = 100 + whole_secs(FRESH_FOR) - 1;
        assert_eq!(people.wanted(&ids, now), ["U2"]);
        assert!(people.wanted(&ids, now).is_empty(), "asked already");
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn only_people_are_asked_for() {
        let people = People::load(Path::new("/nonexistent/people.json"));
        let ids: Vec<String> = ["B1", "U1", "", "W1"]
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(people.wanted(&ids, 200), ["U1", "W1"]);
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
            .map(ToString::to_string)
            .collect();
        assert_eq!(people.wanted(&ids, 200), ["U2"]);
        assert!(people.wanted(&ids, 200).is_empty(), "asked already");
        assert_eq!(people.wanted(&ids, 100 + whole_secs(FRESH_FOR)), ["U1"]);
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
        std::fs::remove_file(&file).ok();
    }
}
