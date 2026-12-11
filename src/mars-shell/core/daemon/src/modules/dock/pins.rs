use std::io;
use std::path::Path;

use toml_edit::DocumentMut;

use crate::modules::theme::settings_file::{Entry, SettingsError, update_table};

const TABLE: &str = "dock";
const PINNED: &str = "pinned";
const DEFAULT_PINS: [&str; 5] = [
    "com.marslinux.files",
    "zen",
    "com.mitchellh.ghostty",
    "com.marslinux.store",
    "com.marslinux.settings",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pins(Vec<String>);

impl Default for Pins {
    fn default() -> Pins {
        Pins(DEFAULT_PINS.map(String::from).to_vec())
    }
}

impl Pins {
    pub(super) async fn read(settings: &Path) -> Pins {
        match tokio::fs::read_to_string(settings).await {
            Ok(text) => Pins::in_settings(&text, settings),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Pins::default(),
            Err(error) => {
                log::warn!(
                    "{}: {error}; the dock keeps its default apps",
                    settings.display()
                );
                Pins::default()
            }
        }
    }

    fn in_settings(text: &str, settings: &Path) -> Pins {
        let Ok(document) = text.parse::<DocumentMut>() else {
            log::warn!(
                "{} isn't TOML: the dock keeps its default apps",
                settings.display()
            );
            return Pins::default();
        };
        let Some(listed) = document
            .get(TABLE)
            .and_then(|table| table.get(PINNED))
            .and_then(toml_edit::Item::as_array)
        else {
            return Pins::default();
        };
        Pins(
            listed
                .iter()
                .filter_map(|app| app.as_str().map(str::to_string))
                .collect(),
        )
    }

    pub(super) fn write(&self, settings: &Path) -> Result<(), SettingsError> {
        update_table(settings, TABLE, &[(PINNED, Entry::Texts(self.0.clone()))]).map(drop)
    }

    pub(super) fn pin(&mut self, app: &str, before: Option<&str>) {
        self.unpin(app);
        let at = before
            .and_then(|next| self.0.iter().position(|pinned| pinned == next))
            .unwrap_or(self.0.len());
        self.0.insert(at, app.to_string());
    }

    pub(super) fn unpin(&mut self, app: &str) {
        self.0.retain(|pinned| pinned != app);
    }

    #[must_use]
    pub(super) fn as_slice(&self) -> &[String] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(pins: &Pins) -> Vec<&str> {
        pins.as_slice().iter().map(String::as_str).collect()
    }

    #[test]
    fn no_dock_table_reads_as_the_default_apps_and_an_empty_list_as_none() {
        let path = Path::new("settings.toml");
        assert_eq!(
            Pins::in_settings("[bar]\nshape = \"full\"\n", path),
            Pins::default()
        );
        assert_eq!(Pins::in_settings("not [toml", path), Pins::default());
        assert!(
            Pins::in_settings("[dock]\npinned = []\n", path)
                .as_slice()
                .is_empty()
        );
        let mine = Pins::in_settings("[dock]\npinned = [\"zen\", 3, \"mpv\"]\n", path);
        assert_eq!(listed(&mine), ["zen", "mpv"]);
    }

    #[test]
    fn pinning_puts_an_app_at_its_place_once_and_unpinning_takes_it_out() {
        let mut pins = Pins(vec!["a".into(), "b".into(), "c".into()]);
        pins.pin("d", None);
        assert_eq!(listed(&pins), ["a", "b", "c", "d"]);
        pins.pin("c", Some("a"));
        assert_eq!(listed(&pins), ["c", "a", "b", "d"]);
        pins.pin("a", Some("nothing"));
        assert_eq!(listed(&pins), ["c", "b", "d", "a"]);
        pins.pin("d", Some("d"));
        assert_eq!(listed(&pins), ["c", "b", "a", "d"]);
        pins.unpin("b");
        pins.unpin("nothing");
        assert_eq!(listed(&pins), ["c", "a", "d"]);
    }

    #[test]
    fn pins_written_read_back_beside_the_other_tables() {
        let folder = std::env::temp_dir().join(format!("dock-pins-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.toml");
        std::fs::write(&path, "[bar]\nshape = \"full\"\n").unwrap();
        let mut pins = Pins::default();
        pins.unpin("zen");
        pins.write(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(text.contains("[bar]"));
        assert_eq!(Pins::in_settings(&text, &path), pins);
    }
}
