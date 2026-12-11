use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;

use serde::Deserialize;
use serde::Serialize;

use super::note::DeviceNote;
use super::note::NoteAction;

const MOST_DISMISSED: usize = 200;
const MOST_SHOWN: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Shown {
    pub(crate) id: u32,
    pub(crate) fingerprint: String,
    pub(crate) clearable: bool,
    #[serde(default)]
    pub(crate) posted: u64,
    #[serde(default)]
    pub(crate) actions: Vec<NoteAction>,
    #[serde(default)]
    pub(crate) reply: Option<NoteAction>,
    #[serde(skip)]
    pub(crate) note: Option<DeviceNote>,
}

impl Shown {
    pub(crate) fn of(id: u32, note: &DeviceNote) -> Self {
        Self {
            id,
            fingerprint: note.fingerprint(),
            clearable: note.clearable,
            posted: note.posted,
            actions: note.actions.clone(),
            reply: note.reply.clone(),
            note: Some(note.clone()),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Owner {
    pub(crate) device: String,
    pub(crate) key: String,
}

#[derive(Debug, PartialEq)]
pub(crate) enum ServerChange {
    Same,
    New { lost_notes: bool },
}

#[derive(Serialize, Deserialize)]
struct Dismissed {
    key: String,
    fingerprint: String,
    posted: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Book {
    server: String,
    devices: HashMap<String, HashMap<String, Shown>>,
    #[serde(default)]
    dismissed: HashMap<String, VecDeque<Dismissed>>,
}

impl Book {
    pub(crate) fn served_by(&mut self, owner: &str) -> ServerChange {
        if self.server == owner {
            return ServerChange::Same;
        }
        owner.clone_into(&mut self.server);
        let lost_notes = !self.devices.is_empty();
        self.devices.clear();
        ServerChange::New { lost_notes }
    }

    pub(crate) fn shown(&self, device: &str, key: &str) -> Option<&Shown> {
        self.devices.get(device)?.get(key)
    }

    pub(crate) fn has_room(&self, device: &str, key: &str) -> bool {
        self.devices
            .get(device)
            .is_none_or(|notes| notes.len() < MOST_SHOWN || notes.contains_key(key))
    }

    pub(crate) fn shown_mut(&mut self, device: &str, key: &str) -> Option<&mut Shown> {
        self.devices.get_mut(device)?.get_mut(key)
    }

    pub(crate) fn take_by_id(&mut self, id: u32) -> Option<(Owner, Shown)> {
        let owner = self.owner_of(id)?;
        let shown = self.take(&owner.device, &owner.key)?;
        Some((owner, shown))
    }

    pub(crate) fn record(&mut self, device: &str, key: &str, shown: Shown) {
        self.devices
            .entry(device.to_owned())
            .or_default()
            .insert(key.to_owned(), shown);
    }

    pub(crate) fn take(&mut self, device: &str, key: &str) -> Option<Shown> {
        let notes = self.devices.get_mut(device)?;
        let shown = notes.remove(key);
        if notes.is_empty() {
            self.devices.remove(device);
        }
        shown
    }

    pub(crate) fn owner_of(&self, id: u32) -> Option<Owner> {
        self.devices.iter().find_map(|(device, notes)| {
            notes
                .iter()
                .find(|(_, shown)| shown.id == id)
                .map(|(key, _)| Owner {
                    device: device.clone(),
                    key: key.clone(),
                })
        })
    }

    pub(crate) fn keep_only(&mut self, device: &str, active: &HashSet<String>) -> Vec<Shown> {
        if let Some(dismissed) = self.dismissed.get_mut(device) {
            dismissed.retain(|note| active.contains(&note.key));
        }
        let Some(notes) = self.devices.get_mut(device) else {
            return Vec::new();
        };
        let gone: Vec<String> = notes
            .keys()
            .filter(|key| !active.contains(*key))
            .cloned()
            .collect();
        let closed = gone.iter().filter_map(|key| notes.remove(key)).collect();
        if notes.is_empty() {
            self.devices.remove(device);
        }
        closed
    }

    pub(crate) fn forget(&mut self, device: &str) -> Vec<Shown> {
        self.dismissed.remove(device);
        self.devices
            .remove(device)
            .map(|notes| notes.into_values().collect())
            .unwrap_or_default()
    }

    pub(crate) fn dismissed(&mut self, device: &str, key: &str, shown: &Shown) {
        let dismissed = self.dismissed.entry(device.to_owned()).or_default();
        dismissed.retain(|note| note.key != key);
        if dismissed.len() == MOST_DISMISSED {
            dismissed.pop_front();
        }
        dismissed.push_back(Dismissed {
            key: key.to_owned(),
            fingerprint: shown.fingerprint.clone(),
            posted: shown.posted,
        });
    }

    pub(crate) fn was_dismissed(
        &self,
        device: &str,
        key: &str,
        fingerprint: &str,
        posted: u64,
    ) -> bool {
        self.dismissed.get(device).is_some_and(|dismissed| {
            dismissed.iter().any(|note| {
                note.key == key && note.fingerprint == fingerprint && note.posted == posted
            })
        })
    }

    pub(crate) fn removed_on_device(&mut self, device: &str, key: &str) -> Option<Shown> {
        if let Some(dismissed) = self.dismissed.get_mut(device) {
            dismissed.retain(|note| note.key != key);
        }
        self.take(device, key)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TABLET: &str = "tablet";

    fn note(key: &str, text: &str) -> DeviceNote {
        DeviceNote::read(&json!({
            "key": key,
            "app": "org.example.chat",
            "appName": "Chat",
            "title": "Alice",
            "text": text,
            "clearable": true,
        }))
        .unwrap()
    }

    #[test]
    fn a_laptop_id_leads_back_to_its_device_and_key() {
        let mut book = Book::default();
        book.record(TABLET, "a", Shown::of(7, &note("a", "hi")));
        book.record("phone", "b", Shown::of(8, &note("b", "hi")));
        assert_eq!(
            book.owner_of(8),
            Some(Owner {
                device: "phone".to_owned(),
                key: "b".to_owned()
            })
        );
        assert_eq!(book.owner_of(9), None);
    }

    #[test]
    fn keeping_only_the_active_closes_the_rest() {
        let mut book = Book::default();
        book.record(TABLET, "a", Shown::of(1, &note("a", "hi")));
        book.record(TABLET, "b", Shown::of(2, &note("b", "hi")));
        let active = HashSet::from(["b".to_owned()]);
        let closed: Vec<u32> = book
            .keep_only(TABLET, &active)
            .into_iter()
            .map(|shown| shown.id)
            .collect();
        assert_eq!(closed, [1]);
        assert!(book.shown(TABLET, "b").is_some());
        assert_eq!(book.keep_only(TABLET, &HashSet::new()).len(), 1);
        assert!(book.shown(TABLET, "b").is_none());
    }

    fn posted_at(key: &str, text: &str, posted: u64) -> Shown {
        Shown {
            posted,
            ..Shown::of(1, &note(key, text))
        }
    }

    #[test]
    fn a_dismissed_note_stays_dismissed_until_it_changes_or_goes() {
        let mut book = Book::default();
        let first = posted_at("a", "hi", 10);
        let hi = first.fingerprint.as_str();
        book.dismissed(TABLET, "a", &first);
        assert!(book.was_dismissed(TABLET, "a", hi, 10));
        assert!(!book.was_dismissed(TABLET, "a", hi, 20));
        assert!(!book.was_dismissed(TABLET, "a", &note("a", "again").fingerprint(), 10));
        book.removed_on_device(TABLET, "a");
        assert!(!book.was_dismissed(TABLET, "a", hi, 10));
    }

    #[test]
    fn the_dismissed_list_is_bounded() {
        let mut book = Book::default();
        let shown = posted_at("any", "hi", 0);
        for index in 0..=MOST_DISMISSED {
            book.dismissed(TABLET, &index.to_string(), &shown);
        }
        assert!(!book.was_dismissed(TABLET, "0", &shown.fingerprint, 0));
        assert!(book.was_dismissed(TABLET, &MOST_DISMISSED.to_string(), &shown.fingerprint, 0));
    }

    #[test]
    fn one_device_shows_only_so_many_notes() {
        let mut book = Book::default();
        for index in 0..MOST_SHOWN {
            let key = index.to_string();
            assert!(book.has_room(TABLET, &key));
            book.record(TABLET, &key, Shown::of(1, &note(&key, "hi")));
        }
        assert!(!book.has_room(TABLET, "one more"));
        assert!(book.has_room(TABLET, "0"));
        assert!(book.has_room("phone", "one more"));
    }

    #[test]
    fn a_new_server_forgets_every_id() {
        let mut book = Book::default();
        assert_eq!(
            book.served_by(":1.20"),
            ServerChange::New { lost_notes: false }
        );
        book.record(TABLET, "a", Shown::of(1, &note("a", "hi")));
        assert_eq!(book.served_by(":1.20"), ServerChange::Same);
        assert!(book.shown(TABLET, "a").is_some());
        assert_eq!(
            book.served_by(":1.31"),
            ServerChange::New { lost_notes: true }
        );
        assert!(book.shown(TABLET, "a").is_none());
    }

    #[test]
    fn the_kept_book_keeps_ids_and_dismissals() {
        let mut book = Book::default();
        book.served_by(":1.20");
        book.record(TABLET, "a", Shown::of(1, &note("a", "hi")));
        let dismissed = posted_at("b", "bye", 10);
        book.dismissed(TABLET, "b", &dismissed);
        let kept: Book = serde_json::from_str(&serde_json::to_string(&book).unwrap()).unwrap();
        assert_eq!(kept.shown(TABLET, "a").map(|shown| shown.id), Some(1));
        assert!(kept.was_dismissed(TABLET, "b", &dismissed.fingerprint, 10));
        assert_eq!(kept.server, ":1.20");
    }

    #[test]
    fn the_kept_book_holds_no_title_or_text() {
        let mut book = Book::default();
        book.record(TABLET, "a", Shown::of(1, &note("a", "secret plans")));
        let kept = serde_json::to_string(&book).unwrap();
        assert!(!kept.contains("secret") && !kept.contains("Alice"));
    }
}
