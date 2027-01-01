use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Stat};
use serde_json::{Value, json};

use super::super::files::listing::is_decodable_image;
use super::super::files::mime::{self, MimeDb};
use super::job::ClashAnswer;
use super::walking;
use crate::mailbox::CmdError;
use crate::util::wire_path::wire_path;

pub(super) const TOPIC_FAMILY: &str = "fileops.clashes/";
const COARSEST_CLOCK_SECONDS: u64 = 2;

#[derive(Clone, Debug)]
pub(super) struct Side {
    pub path: PathBuf,
    pub kind: &'static str,
    pub size: u64,
    pub modified: i64,
}

impl Side {
    #[must_use]
    pub(super) fn of(path: PathBuf, stat: &Stat) -> Side {
        let kind = match walking::file_type(stat) {
            FileType::Directory => "folder",
            FileType::RegularFile => "file",
            FileType::Symlink => "link",
            _ => "special",
        };
        Side {
            path,
            kind,
            size: if kind == "folder" {
                0
            } else {
                walking::size_of(stat)
            },
            modified: stat.st_mtime,
        }
    }

    #[must_use]
    pub(super) fn looks_like(&self, other: &Side) -> bool {
        self.kind == other.kind
            && self.size == other.size
            && self.modified.abs_diff(other.modified) <= COARSEST_CLOCK_SECONDS
    }

    fn to_json(&self, mime: &MimeDb) -> Value {
        let name = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let mime = if self.kind == "folder" {
            mime::FOLDER
        } else {
            mime.by_name(&name)
        };
        json!({
            "path": wire_path(&self.path),
            "kind": self.kind,
            "size": self.size,
            "modified": self.modified * 1000,
            "mime": mime,
            "image": is_decodable_image(mime, Some(self.size)),
        })
    }
}

#[derive(Clone, Debug)]
pub(super) enum Reason {
    Exists(Side),
    BadName(OsString),
}

#[derive(Clone, Debug)]
pub(super) struct Clash {
    pub name: String,
    pub source: Side,
    pub reason: Reason,
}

impl Clash {
    #[must_use]
    pub(super) fn asked_about(&self) -> &Side {
        match &self.reason {
            Reason::Exists(target) => target,
            Reason::BadName(_) => &self.source,
        }
    }

    #[must_use]
    pub(super) fn landed_already(&self) -> bool {
        match &self.reason {
            Reason::Exists(target) => target.looks_like(&self.source),
            Reason::BadName(_) => false,
        }
    }

    #[must_use]
    pub(super) fn replaceable(&self) -> bool {
        match &self.reason {
            Reason::Exists(target) => self.source.kind != "folder" && target.kind != "folder",
            Reason::BadName(_) => false,
        }
    }

    fn to_json(&self, id: usize, mime: &MimeDb) -> Value {
        let (reason, target, proposed) = match &self.reason {
            Reason::Exists(target) => ("exists", Some(target), None),
            Reason::BadName(proposed) => ("bad_name", None, Some(proposed.to_string_lossy())),
        };
        let newer = target.map(|target| match self.source.modified.cmp(&target.modified) {
            Ordering::Greater => "source",
            Ordering::Less => "target",
            Ordering::Equal => "same",
        });
        json!({
            "id": id,
            "reason": reason,
            "name": self.name,
            "into_path": target.map(|target| wire_path(&target.path)),
            "source": self.source.to_json(mime),
            "target": target.map(|target| target.to_json(mime)),
            "newer": newer,
            "replaceable": self.replaceable(),
            "proposed": proposed,
        })
    }
}

#[must_use]
pub(super) fn rows(clashes: &[Clash], mime: &MimeDb) -> Vec<Value> {
    clashes
        .iter()
        .enumerate()
        .map(|(id, clash)| clash.to_json(id, mime))
        .collect()
}

#[must_use]
pub(super) fn ask_message(clashes: &[Clash]) -> String {
    let bad_names = clashes
        .iter()
        .filter(|clash| matches!(clash.reason, Reason::BadName(_)))
        .count();
    let existing = clashes.len() - bad_names;
    let there = match existing {
        0 => None,
        1 => Some("An item with the same name is already there".to_string()),
        many => Some(format!(
            "{many} items with the same names are already there"
        )),
    };
    let unheld = match bad_names {
        0 => None,
        1 => Some("A name this drive can't hold needs changing".to_string()),
        many => Some(format!("{many} names this drive can't hold need changing")),
    };
    [there, unheld]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("; ")
}

#[must_use]
pub(super) fn replaced_targets(clashes: &[Clash], answers: &Answers) -> Vec<PathBuf> {
    clashes
        .iter()
        .filter(|clash| clash.replaceable())
        .filter_map(|clash| match &clash.reason {
            Reason::Exists(target) => Some(&target.path),
            Reason::BadName(_) => None,
        })
        .filter(|target| answers.for_existing(target) == Some(ClashAnswer::Replace))
        .cloned()
        .collect()
}

#[derive(Clone, Debug, Default)]
pub(super) struct Answers {
    existing: HashMap<PathBuf, ClashAnswer>,
    renamed: HashMap<PathBuf, ClashAnswer>,
    otherwise: Option<ClashAnswer>,
}

impl Answers {
    #[must_use]
    pub(super) fn always(answer: ClashAnswer) -> Answers {
        Answers {
            otherwise: Some(answer),
            ..Answers::default()
        }
    }

    #[must_use]
    pub(super) fn each(
        clashes: &[Clash],
        ticks: impl IntoIterator<Item = Option<ClashAnswer>>,
    ) -> Answers {
        let mut answers = Answers::default();
        for (clash, tick) in clashes.iter().zip(ticks) {
            let Some(tick) = tick else {
                continue;
            };
            match &clash.reason {
                Reason::Exists(target) => answers.existing.insert(target.path.clone(), tick),
                Reason::BadName(_) => answers.renamed.insert(clash.source.path.clone(), tick),
            };
        }
        answers
    }

    #[must_use]
    pub(super) fn for_existing(&self, target: &Path) -> Option<ClashAnswer> {
        self.existing.get(target).copied().or(self.otherwise)
    }

    #[must_use]
    pub(super) fn skips_bad_name(&self, source: &Path) -> bool {
        self.renamed.get(source) == Some(&ClashAnswer::Skip)
    }
}

pub(super) fn ticks(each: &Value, count: usize) -> Result<Vec<ClashAnswer>, CmdError> {
    let refused = || {
        CmdError::bad_request(format!(
            "each: [[clash id, replace|keep_both|skip]] naming all {count} clashes"
        ))
    };
    let mut ticks = vec![None; count];
    for pair in each.as_array().ok_or_else(refused)? {
        let id = pair[0].as_u64().and_then(|id| usize::try_from(id).ok());
        let tick: ClashAnswer = pair[1]
            .as_str()
            .ok_or_else(refused)?
            .parse()
            .map_err(|_| refused())?;
        let slot = id.and_then(|id| ticks.get_mut(id)).ok_or_else(refused)?;
        *slot = Some(tick);
    }
    ticks.into_iter().collect::<Option<_>>().ok_or_else(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_must_tick_every_clash_once_with_a_known_word() {
        assert_eq!(
            ticks(&json!([[1, "skip"], [0, "replace"]]), 2).unwrap(),
            vec![ClashAnswer::Replace, ClashAnswer::Skip]
        );
        assert!(ticks(&json!([[0, "replace"]]), 2).is_err());
        assert!(ticks(&json!([[0, "keep_new"]]), 1).is_err());
        assert!(ticks(&json!([[3, "keep_both"]]), 1).is_err());
        assert!(ticks(&json!({"0": "keep_both"}), 1).is_err());
    }

    fn existing(target: &str) -> Clash {
        let side = |path: &str| Side {
            path: PathBuf::from(path),
            kind: "file",
            size: 1,
            modified: 0,
        };
        Clash {
            name: "a.txt".into(),
            source: side("/from/a.txt"),
            reason: Reason::Exists(side(target)),
        }
    }

    #[test]
    fn an_answer_for_all_covers_only_the_clashes_the_scan_listed() {
        let clashes = [existing("/into/a.txt")];

        let answers = Answers::each(&clashes, [Some(ClashAnswer::Replace)]);

        assert_eq!(
            answers.for_existing(Path::new("/into/a.txt")),
            Some(ClashAnswer::Replace)
        );
        assert_eq!(answers.for_existing(Path::new("/into/b.txt")), None);
        assert!(!answers.skips_bad_name(Path::new("/from/b.txt")));
    }

    #[test]
    fn a_side_sends_its_modified_time_in_milliseconds_like_file_rows() {
        let side = Side {
            path: PathBuf::from("/into/a.txt"),
            kind: "file",
            size: 1,
            modified: 1_700_000_000,
        };
        let mime = MimeDb::from_folders(Vec::new());

        assert_eq!(side.to_json(&mime)["modified"], 1_700_000_000_000_i64);
    }
}
