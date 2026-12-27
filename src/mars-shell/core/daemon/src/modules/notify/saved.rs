use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::choices::Choices;
use super::length::Length;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::py;
use crate::util::xdg;

const DND: &str = "dnd";
const DND_UNTIL: &str = "until";
const DND_FOR: &str = "for";
const NIGHT_OFF_UNTIL: &str = "night_off_until";
const APPS: &str = "apps";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Saved {
    pub(super) dnd: bool,
    pub(super) dnd_until: Option<u64>,
    pub(super) dnd_for: Option<Length>,
    pub(super) night_off_until: Option<u64>,
    pub(super) choices: Choices,
}

#[must_use]
pub(super) fn file() -> PathBuf {
    xdg::state().join("mars/notifications.json")
}

impl Saved {
    #[must_use]
    pub(super) fn load(path: &Path, now_s: u64) -> Saved {
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .unwrap_or_default();
        let dnd_until = saved[DND_UNTIL].as_u64();
        let dnd = py::truthy(&saved[DND]) && dnd_until.is_none_or(|until| until > now_s);
        let mut choices = Choices::saved(&saved[APPS]);
        choices.end_timed(now_s);
        Saved {
            dnd,
            dnd_until: dnd_until.filter(|_| dnd),
            dnd_for: Length::saved(&saved[DND_FOR]),
            night_off_until: saved[NIGHT_OFF_UNTIL].as_u64(),
            choices,
        }
    }

    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        let text = json!({
            DND: self.dnd,
            DND_UNTIL: self.dnd_until,
            DND_FOR: self.dnd_for.map(Length::json),
            NIGHT_OFF_UNTIL: self.night_off_until,
            APPS: self.choices.json(),
        });
        write_atomically(path, text.to_string().as_bytes(), Link::Replace)
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn read_back(text: &str, name: &str) -> Saved {
        let path = env::temp_dir().join(format!("mars-saved-{name}-{}", process::id()));
        fs::write(&path, text).expect("written");
        let saved = Saved::load(&path, NOW);
        fs::remove_file(&path).expect("removed");
        saved
    }

    #[test]
    fn a_file_from_before_apps_had_a_choice_still_loads() {
        let on = Saved {
            dnd: true,
            ..Saved::default()
        };
        assert_eq!(read_back(r#"{"dnd": true}"#, "old"), on);
        let timed = read_back(
            &json!({"dnd": true, "until": NOW + 60}).to_string(),
            "timed",
        );
        assert_eq!(timed.dnd_until, Some(NOW + 60));
        let over = read_back(&json!({"dnd": true, "until": NOW - 60}).to_string(), "over");
        assert_eq!(over, Saved::default());
    }

    #[test]
    fn an_unreadable_file_mutes_nothing() {
        for (name, text) in [("cut", r#"{"dnd": tr"#), ("list", "[1]"), ("empty", "")] {
            assert_eq!(read_back(text, name), Saved::default(), "{name}");
        }
        assert_eq!(Saved::load(Path::new("/nowhere"), NOW), Saved::default());
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut choices = Choices::default();
        let quiet = json!({"level": "quiet", "for_s": 60});
        choices.change("chat", &quiet, NOW).expect("a choice");
        let saved = Saved {
            dnd: true,
            dnd_until: Some(NOW + 5),
            dnd_for: Some(Length::Morning),
            night_off_until: Some(NOW + 9),
            choices,
        };
        let path = env::temp_dir().join(format!("mars-saved-{}/file.json", process::id()));
        saved.write(&path).expect("written");
        assert_eq!(Saved::load(&path, NOW), saved);
        assert!(Saved::load(&path, NOW + 61).choices.next_end().is_none());
        fs::remove_dir_all(path.parent().expect("a folder")).expect("removed");
    }
}
