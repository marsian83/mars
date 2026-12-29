use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;

const KEPT_UNUSED_FOR_S: f64 = 14.0 * 86400.0;
const USE_WRITTEN_AFTER_S: f64 = 3600.0;
const WORKTREES: &str = "/worktrees/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InUse {
    pub(crate) folder: PathBuf,
    pub(crate) from_afar: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    switched: Option<bool>,
    used_at: f64,
}

impl Kept {
    fn listed(self, now: f64) -> bool {
        self.switched == Some(true) || now - self.used_at < KEPT_UNUSED_FOR_S
    }
}

pub(super) struct Folders {
    file: PathBuf,
    home: PathBuf,
    never_in: [PathBuf; 2],
    kept: BTreeMap<PathBuf, Kept>,
}

impl Folders {
    #[must_use]
    pub(super) fn read(file: PathBuf, home: PathBuf, never_in: [PathBuf; 2]) -> Folders {
        let kept = match fs::read(&file) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|error| {
                log::warn!("{}: {error}", file.display());
                BTreeMap::new()
            }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    log::warn!("{}: {error}", file.display());
                }
                BTreeMap::new()
            }
        };
        Folders {
            file,
            home,
            never_in,
            kept,
        }
    }

    #[must_use]
    pub(super) fn listed(&self, now: f64) -> Vec<(PathBuf, bool)> {
        self.kept
            .iter()
            .filter(|(folder, kept)| kept.listed(now) && folder.is_dir())
            .map(|(folder, kept)| (folder.clone(), kept.switched != Some(false)))
            .collect()
    }

    pub(super) fn used(&mut self, folder: &Path, now: f64) -> bool {
        if let Some(kept) = self.kept.get_mut(folder) {
            if now - kept.used_at < USE_WRITTEN_AFTER_S {
                return false;
            }
            kept.used_at = now;
        } else {
            if !self.may_join(folder) {
                return false;
            }
            let joined = Kept {
                switched: None,
                used_at: now,
            };
            self.kept.insert(folder.to_path_buf(), joined);
        }
        true
    }

    #[must_use]
    pub(super) fn has(&self, folder: &Path) -> bool {
        self.kept.contains_key(folder)
    }

    pub(super) fn switch(&mut self, folder: &Path, on: bool) -> io::Result<()> {
        let Some(kept) = self.kept.get_mut(folder) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let was = kept.switched.replace(on);
        let written = self.write();
        if written.is_err()
            && let Some(kept) = self.kept.get_mut(folder)
        {
            kept.switched = was;
        }
        written
    }

    pub(super) fn write(&self) -> io::Result<()> {
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent)?;
        }
        let partial = self.file.with_extension("new");
        fs::write(&partial, serde_json::to_vec_pretty(&self.kept)?)?;
        fs::rename(partial, &self.file)
    }

    fn may_join(&self, folder: &Path) -> bool {
        let passing = [
            env::temp_dir(),
            PathBuf::from("/tmp"),
            PathBuf::from("/var/tmp"),
            self.home.join(".cache"),
        ];
        folder.is_absolute()
            && !self.home.starts_with(folder)
            && !(passing.iter().chain(&self.never_in)).any(|place| folder.starts_with(place))
            && !is_worktree(folder)
    }
}

fn is_worktree(folder: &Path) -> bool {
    fs::read_to_string(folder.join(".git")).is_ok_and(|link| link.contains(WORKTREES))
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    const DAY_S: f64 = 86400.0;

    fn folders(name: &str) -> (Folders, PathBuf) {
        let beside_the_test = env::current_exe().unwrap();
        let home = beside_the_test.with_file_name(format!("folders-{name}-{}", process::id()));
        let site = home.join("site");
        fs::remove_dir_all(&home).ok();
        fs::create_dir_all(&site).unwrap();
        let file = home.join("state/folders.json");
        (
            Folders::read(file, home.clone(), [home.join(".claude"), home.join("run")]),
            site,
        )
    }

    #[test]
    fn a_folder_joins_by_itself_and_leaves_after_14_unused_days() {
        let (mut folders, site) = folders("joins");
        assert!(folders.used(&site, 0.0));
        assert_eq!(folders.listed(13.0 * DAY_S), [(site.clone(), true)]);
        assert!(folders.listed(15.0 * DAY_S).is_empty());
        fs::remove_dir_all(&folders.home).unwrap();
    }

    #[test]
    fn a_folder_you_switched_on_stays_and_one_switched_off_stays_off() {
        let (mut folders, site) = folders("switched");
        folders.used(&site, 0.0);
        folders.switch(&site, true).unwrap();
        assert_eq!(folders.listed(90.0 * DAY_S), [(site.clone(), true)]);
        folders.switch(&site, false).unwrap();
        assert!(folders.listed(90.0 * DAY_S).is_empty());
        folders.used(&site, 91.0 * DAY_S);
        assert_eq!(folders.listed(91.0 * DAY_S), [(site.clone(), false)]);
        let again = Folders::read(
            folders.file.clone(),
            folders.home.clone(),
            folders.never_in.clone(),
        );
        assert!(again.has(&site));
        fs::remove_dir_all(&folders.home).unwrap();
    }

    #[test]
    fn home_passing_folders_and_worktrees_never_join() {
        let (mut folders, site) = folders("skipped");
        let home = folders.home.clone();
        let tree = home.join("site-tree");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join(".git"), "gitdir: /x/.git/worktrees/site-tree\n").unwrap();
        for folder in [
            home.clone(),
            home.parent().unwrap().to_path_buf(),
            home.join(".cache/x"),
            home.join(".claude/x"),
            home.join("run/mars-ext-claude"),
            PathBuf::from("/tmp/x"),
            tree,
        ] {
            assert!(!folders.used(&folder, 0.0), "{}", folder.display());
        }
        assert!(folders.used(&site, 0.0));
        fs::remove_dir_all(&home).unwrap();
    }
}
