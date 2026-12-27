use std::fs;
use std::mem;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ignore::{
    DirEntry, Error, ParallelVisitor, ParallelVisitorBuilder, WalkBuilder, WalkParallel, WalkState,
};

use super::super::trash::{Mount, MountTable};
use super::names::{Chunk, Likelihood, Names, Reach};
use crate::modules::fileops::mounts::MountKind;
use crate::util::jobs::StopFlag;

const CHUNK_NAMES: usize = 1024;
const CACHE_FOLDER_TAG: &str = "CACHEDIR.TAG";
const PACKAGES_FOLDER: &str = "node_modules";

struct RootMount {
    table: MountTable,
    top: Option<PathBuf>,
}

impl RootMount {
    fn of(real_root: &Path, table: MountTable) -> RootMount {
        let top = table.mount_of(real_root).map(|mount| mount.top.clone());
        RootMount { table, top }
    }

    fn holds(&self, real: &Path) -> bool {
        match self.table.mount_of(real) {
            Some(mount) => self.top.as_ref() == Some(&mount.top) || walkable(mount),
            None => self.top.is_none(),
        }
    }
}

fn walkable(mount: &Mount) -> bool {
    MountKind::from_file_system(&mount.file_system) == MountKind::Local
}

fn is_cache(folder: &DirEntry) -> bool {
    folder.file_name() == PACKAGES_FOLDER || folder.path().join(CACHE_FOLDER_TAG).exists()
}

type SetAside = Arc<Mutex<Vec<PathBuf>>>;

pub(super) struct FolderWalk<'names> {
    real_root: PathBuf,
    hidden_shown: bool,
    mount: Arc<RootMount>,
    names: &'names Names,
    stop: &'names StopFlag,
}

impl<'names> FolderWalk<'names> {
    pub(super) fn of(
        root: &Path,
        hidden_shown: bool,
        names: &'names Names,
        stop: &'names StopFlag,
    ) -> FolderWalk<'names> {
        let real_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        FolderWalk {
            mount: Arc::new(RootMount::of(&real_root, MountTable::read())),
            real_root,
            hidden_shown,
            names,
            stop,
        }
    }

    pub(super) fn run(&self) {
        let set_aside = Arc::new(Mutex::default());
        self.collect(
            Likelihood::Likely,
            self.walker(std::slice::from_ref(&self.real_root), Some(&set_aside)),
        );
        let caches = mem::take(&mut *set_aside.lock().unwrap_or_else(PoisonError::into_inner));
        self.collect(Likelihood::Unlikely, self.walker(&caches, None));
        self.names.finish();
    }

    fn collect(&self, likelihood: Likelihood, walker: WalkParallel) {
        walker.visit(&mut Pass {
            walk: self,
            likelihood,
        });
    }

    fn walker(&self, roots: &[PathBuf], set_aside: Option<&SetAside>) -> WalkParallel {
        let (mount, hidden_shown) = (Arc::clone(&self.mount), self.hidden_shown);
        let set_aside = set_aside.map(Arc::clone);
        WalkBuilder::from_iter(roots)
            .standard_filters(false)
            .filter_entry(move |entry| {
                if !hidden_shown && entry.file_name().as_bytes().starts_with(b".") {
                    return false;
                }
                if !entry.file_type().is_some_and(|kind| kind.is_dir()) {
                    return true;
                }
                if !mount.holds(entry.path()) {
                    return false;
                }
                match &set_aside {
                    Some(set_aside) if is_cache(entry) => {
                        let mut folders = set_aside.lock().unwrap_or_else(PoisonError::into_inner);
                        folders.push(entry.path().to_path_buf());
                        false
                    }
                    _ => true,
                }
            })
            .build_parallel()
    }
}

struct Pass<'walk> {
    walk: &'walk FolderWalk<'walk>,
    likelihood: Likelihood,
}

impl<'walk> ParallelVisitorBuilder<'walk> for Pass<'walk> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 'walk> {
        let pass = Pass { ..*self };
        Box::new(Collector {
            chunk: Chunk::of(pass.likelihood),
            pass,
        })
    }
}

struct Collector<'walk> {
    pass: Pass<'walk>,
    chunk: Chunk,
}

impl Collector<'_> {
    fn note(&mut self, entry: &DirEntry) {
        let Ok(below) = entry.path().strip_prefix(&self.pass.walk.real_root) else {
            return;
        };
        let (Some(folder), Some(name)) = (below.parent(), below.file_name()) else {
            return;
        };
        self.chunk.push(folder, name);
    }

    fn hand_over(&mut self) -> Reach {
        let chunk = mem::replace(&mut self.chunk, Chunk::of(self.pass.likelihood));
        self.pass.walk.names.add(chunk)
    }
}

impl ParallelVisitor for Collector<'_> {
    fn visit(&mut self, entry: Result<DirEntry, Error>) -> WalkState {
        if self.pass.walk.stop.is_set() {
            return WalkState::Quit;
        }
        if let Ok(entry) = entry {
            self.note(&entry);
        }
        if self.chunk.len() < CHUNK_NAMES {
            return WalkState::Continue;
        }
        match self.hand_over() {
            Reach::Whole => WalkState::Continue,
            Reach::Capped => WalkState::Quit,
        }
    }
}

impl Drop for Collector<'_> {
    fn drop(&mut self) {
        self.hand_over();
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::super::best::query_pattern;
    use super::*;

    fn mount(top: &str, file_system: &str) -> Mount {
        Mount {
            top: PathBuf::from(top),
            file_system: file_system.into(),
            source: String::new(),
            super_options: String::new(),
            read_only: false,
        }
    }

    #[test]
    fn the_walk_crosses_into_local_disks_but_not_onto_removable_or_stalling_mounts() {
        let table = MountTable::new(
            vec![
                mount("/", "ext4"),
                mount("/nowhere/home", "btrfs"),
                mount("/nowhere/home/nas", "fuse.sshfs"),
                mount("/nowhere/home/share", "cifs"),
                mount("/nowhere/home/usb", "vfat"),
                mount("/nowhere/home/ntfs", "fuseblk"),
                mount("/nowhere/home/disc", "iso9660"),
                mount("/nowhere/auto", "autofs"),
                mount("/proc", "proc"),
            ],
            Path::new("/nowhere/home/.local/share/Trash"),
        );
        let root = RootMount::of(Path::new("/"), table);
        assert!(root.holds(Path::new("/nowhere/home")));
        assert!(root.holds(Path::new("/nowhere/home/Documents")));
        assert!(!root.holds(Path::new("/nowhere/home/usb/photos")));
        assert!(!root.holds(Path::new("/nowhere/home/ntfs")));
        assert!(!root.holds(Path::new("/nowhere/home/disc")));
        assert!(!root.holds(Path::new("/nowhere/home/nas")));
        assert!(!root.holds(Path::new("/nowhere/home/nas/photos")));
        assert!(!root.holds(Path::new("/nowhere/home/share")));
        assert!(!root.holds(Path::new("/nowhere/auto")));
        assert!(!root.holds(Path::new("/proc")));
        let table = MountTable::new(
            vec![mount("/", "ext4"), mount("/nowhere/home/nas", "fuse.sshfs")],
            Path::new("/t"),
        );
        let nas = RootMount::of(Path::new("/nowhere/home/nas"), table);
        assert!(nas.holds(Path::new("/nowhere/home/nas/photos")));
    }

    fn file(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    fn walked(root: &Path, hidden_shown: bool) -> Vec<(Likelihood, String)> {
        let names = Names::of_at_most(usize::MAX);
        FolderWalk::of(root, hidden_shown, &names, &StopFlag::default()).run();
        assert_eq!(*names.reach().borrow(), Some(Reach::Whole));
        let mut found: Vec<_> = names
            .chunks_from(0)
            .iter()
            .flat_map(|chunk| {
                chunk
                    .matches(&query_pattern("hit").unwrap())
                    .map(|hit| hit.folder.join(hit.name).to_str().unwrap().to_string())
                    .map(|path| (chunk.likelihood, path))
                    .collect::<Vec<_>>()
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn every_name_is_listed_once_with_caches_as_unlikely() {
        let home = std::env::temp_dir().join(format!("mars-search-walk-{}", std::process::id()));
        fs::remove_dir_all(&home).ok();
        let root = home.join("root");
        fs::create_dir_all(root.join("project/.git")).unwrap();
        fs::write(root.join("project/.gitignore"), "*\n!.hidden-hit\n").unwrap();
        file(&root.join("hit"));
        file(&root.join("project/src/hit"));
        file(&root.join("project/.hidden-hit"));
        file(&root.join("node_modules/hit"));
        file(&root.join("cache/CACHEDIR.TAG"));
        file(&root.join("cache/hit"));
        file(&root.join(".hidden/hit"));
        file(&home.join("outside/hit"));
        symlink(home.join("outside"), root.join("link")).unwrap();
        symlink(&root, home.join("root-link")).unwrap();
        let listed = |likelihood, path: &str| (likelihood, path.to_string());
        let shown = [
            listed(Likelihood::Likely, "hit"),
            listed(Likelihood::Likely, "project/src/hit"),
            listed(Likelihood::Unlikely, "cache/hit"),
            listed(Likelihood::Unlikely, "node_modules/hit"),
        ];
        assert_eq!(walked(&root, false), shown);
        assert_eq!(walked(&home.join("root-link"), false), shown);
        let with_hidden = walked(&root, true);
        assert!(with_hidden.contains(&listed(Likelihood::Likely, ".hidden/hit")));
        assert_eq!(with_hidden.len(), shown.len() + 2);
        fs::remove_dir_all(&home).unwrap();
    }
}
