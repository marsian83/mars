use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use super::entries::Access;
use super::entries::Owner;
use super::entries::TargetEntry;
use super::first_login::FILE_MODE;
use super::first_login::FOLDER_MODE;
use super::first_login::STATE;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateSeed {
    pub folder: PathBuf,
}

impl StateSeed {
    pub const LIVE_FOLDER: &str = "/run/archiso/bootmnt/mars/state-seed";

    #[must_use]
    pub fn on_the_medium() -> Self {
        Self {
            folder: PathBuf::from(Self::LIVE_FOLDER),
        }
    }

    pub fn entries(&self, home: &str, owner: Owner) -> io::Result<Vec<TargetEntry>> {
        let mut entries = Vec::new();
        match fs::symlink_metadata(&self.folder) {
            Ok(found) if found.is_dir() => {}
            Ok(_) => return Err(neither_file_nor_folder(&self.folder)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(entries),
            Err(error) => return Err(error),
        }
        seed_folder(
            &self.folder,
            &format!("{home}/{STATE}"),
            owner,
            &mut entries,
        )?;
        Ok(entries)
    }
}

fn seed_folder(
    from: &Path,
    into: &str,
    owner: Owner,
    entries: &mut Vec<TargetEntry>,
) -> io::Result<()> {
    let mut children = fs::read_dir(from)?.collect::<io::Result<Vec<_>>>()?;
    children.sort_by_key(fs::DirEntry::file_name);
    for child in children {
        let source = child.path();
        let name = child
            .file_name()
            .into_string()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "a name that isn't UTF-8"))?;
        let path = format!("{into}/{name}");
        let kind = child.file_type()?;
        if kind.is_dir() {
            entries.push(TargetEntry::Directory {
                path: path.clone(),
                access: Access::Exact {
                    mode: FOLDER_MODE,
                    owner,
                },
            });
            seed_folder(&source, &path, owner, entries)?;
        } else if kind.is_file() {
            entries.push(TargetEntry::Copy {
                path,
                from: source,
                access: Access::Exact {
                    mode: FILE_MODE,
                    owner,
                },
            });
        } else {
            return Err(neither_file_nor_folder(&source));
        }
    }
    Ok(())
}

fn neither_file_nor_folder(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} is neither a file nor a folder", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: Owner = Owner {
        uid: 1000,
        gid: 1000,
    };

    #[test]
    fn a_missing_seed_seeds_nothing() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let seed = StateSeed {
            folder: host.path().join("state-seed"),
        };
        assert_eq!(seed.entries("/home/alice", ALICE).unwrap(), []);
    }

    #[test]
    fn the_seed_becomes_the_account_s_own_state_folders_and_copies() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let models = host.path().join("mars/models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("model.onnx"), "weights").unwrap();
        let seed = StateSeed {
            folder: host.path().to_owned(),
        };
        let folder = |path: &str| TargetEntry::Directory {
            path: path.to_owned(),
            access: Access::Exact {
                mode: FOLDER_MODE,
                owner: ALICE,
            },
        };
        assert_eq!(
            seed.entries("/home/alice", ALICE).unwrap(),
            [
                folder("/home/alice/.local/state/mars"),
                folder("/home/alice/.local/state/mars/models"),
                TargetEntry::Copy {
                    path: "/home/alice/.local/state/mars/models/model.onnx".to_owned(),
                    from: models.join("model.onnx"),
                    access: Access::Exact {
                        mode: FILE_MODE,
                        owner: ALICE,
                    },
                },
            ]
        );
    }

    #[test]
    fn a_link_in_the_seed_is_refused() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        std::os::unix::fs::symlink("/etc/shadow", host.path().join("shadow")).unwrap();
        let seed = StateSeed {
            folder: host.path().to_owned(),
        };
        assert!(seed.entries("/home/alice", ALICE).is_err());
    }
}
