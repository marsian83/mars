use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;

use super::names::Names;
use super::own_prompt::OwnPrompt;
use super::shell::Shell;

#[derive(Debug, Error)]
enum OfferedError {
    #[error("{}: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Malformed {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[derive(Deserialize)]
struct Listing {
    default: String,
    prompts: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    id: String,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Offered {
    whole: Value,
    ids: Vec<String>,
    default: String,
}

impl Offered {
    fn parsed(whole: Value) -> Result<Offered, serde_json::Error> {
        let listing = Listing::deserialize(&whole)?;
        Ok(Offered {
            ids: listing
                .prompts
                .into_iter()
                .map(|listed| listed.id)
                .collect(),
            default: listing.default,
            whole,
        })
    }

    fn read_file(path: &Path) -> Result<Offered, OfferedError> {
        let malformed = |source| OfferedError::Malformed {
            path: path.to_path_buf(),
            source,
        };
        let text = fs::read_to_string(path).map_err(|source| OfferedError::Unreadable {
            path: path.to_path_buf(),
            source,
        })?;
        let whole: Value = serde_json::from_str(&text).map_err(malformed)?;
        Offered::parsed(whole).map_err(malformed)
    }

    pub(super) fn read(lists: Option<&Path>, shell: &Shell) -> Offered {
        let (Some(lists), Some(file)) = (lists, shell.list_file()) else {
            return Offered::default();
        };
        Offered::read_file(&lists.join(file)).unwrap_or_else(|error| {
            log::warn!("{error}");
            Offered::default()
        })
    }

    pub(super) fn offers(&self, id: &str) -> bool {
        self.ids.iter().any(|offered| offered == id)
    }

    pub(super) fn default_id(&self) -> &str {
        &self.default
    }

    #[must_use]
    pub(super) fn in_effect<'offered>(
        &'offered self,
        picked: Option<&'offered str>,
    ) -> &'offered str {
        picked.filter(|id| self.offers(id)).unwrap_or(&self.default)
    }

    pub(super) fn published(&self, shell: &Shell, names: &Names, own: Option<&OwnPrompt>) -> Value {
        let prompts = self.whole.get("prompts").cloned();
        let listed = json!({
            "shell": shell.name(),
            "listed": shell.list_file().is_some(),
            "default": self.default,
            "columns": self.whole.get("columns").cloned().unwrap_or_else(|| json!(0)),
            "prompts": prompts.unwrap_or_else(|| json!([])),
            "own": own.map(OwnPrompt::published),
        });
        names.swapped_into(listed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered() -> Offered {
        Offered::parsed(json!({
            "default": "robbyrussell",
            "columns": 68,
            "prompts": [
                {"id": "robbyrussell", "lines": []},
                {"id": "agnoster", "lines": [[["x", 1, null, "b"]]]},
            ],
        }))
        .unwrap()
    }

    #[test]
    fn the_listed_ids_and_default_come_from_the_file_kept_whole() {
        let offered = offered();
        assert_eq!(offered.ids, ["robbyrussell", "agnoster"]);
        assert_eq!(offered.default_id(), "robbyrussell");
        assert_eq!(offered.whole["columns"], 68);
        assert!(offered.offers("agnoster"));
        assert!(!offered.offers("af-magic"));
    }

    #[test]
    fn an_unset_or_unlisted_pick_means_the_default() {
        let offered = offered();
        assert_eq!(offered.in_effect(Some("agnoster")), "agnoster");
        assert_eq!(offered.in_effect(None), "robbyrussell");
        assert_eq!(offered.in_effect(Some("dropped")), "robbyrussell");
    }

    #[test]
    fn a_file_without_a_default_or_ids_is_refused() {
        assert!(Offered::parsed(json!({"prompts": [{"id": "a"}]})).is_err());
        assert!(Offered::parsed(json!({"default": "a", "prompts": [{"lines": []}]})).is_err());
    }

    #[test]
    fn a_shell_without_a_list_is_published_as_not_listed() {
        let shell = Shell::Other("nu".into());
        let published =
            Offered::default().published(&shell, &Names::from_raw("alice", "laptop"), None);
        assert_eq!(published["listed"], false);
        assert_eq!(published["prompts"], json!([]));
    }
}
