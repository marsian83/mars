use std::ffi::{CStr, CString};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::fs::{AtFlags, Mode, Stat};
use rustix::io::Errno;

use super::jobs::StopFlag;
use super::tree_walk::{FOLDER_FLAGS, is_folder, names_in, open_folder};

const LOOK_AT_THE_LIMIT_EVERY: Duration = Duration::from_millis(200);

pub trait FolderCounter: Sync {
    type Mark: Send;

    fn opened(&self, mark: &mut Self::Mark, folder: BorrowedFd<'_>, names: &[CString]);

    fn avoids(&self, mark: &Self::Mark, name: &CStr) -> bool;

    fn found(&self, mark: &mut Self::Mark, name: &CStr, stat: &Stat) -> Option<Self::Mark>;

    fn unreadable(&self, mark: &mut Self::Mark);

    fn closed(&self, mark: Self::Mark);
}

pub struct Root<Mark> {
    pub path: PathBuf,
    pub mark: Mark,
}

enum Place {
    Path(PathBuf),
    Inside {
        parent: Arc<OwnedFd>,
        name: CString,
        stat: Box<Stat>,
    },
}

struct Folder<Mark> {
    place: Place,
    mark: Mark,
}

struct Waiting<Mark> {
    folders: Vec<Folder<Mark>>,
    being_read: usize,
}

pub struct SharedWalk<'run, C: FolderCounter> {
    counter: &'run C,
    stop: &'run StopFlag,
    most_threads: &'run AtomicUsize,
    waiting: Mutex<Waiting<C::Mark>>,
    changed: Condvar,
}

impl<'run, C: FolderCounter> SharedWalk<'run, C> {
    #[must_use]
    pub fn new(
        counter: &'run C,
        stop: &'run StopFlag,
        most_threads: &'run AtomicUsize,
    ) -> SharedWalk<'run, C> {
        SharedWalk {
            counter,
            stop,
            most_threads,
            waiting: Mutex::new(Waiting {
                folders: Vec::new(),
                being_read: 0,
            }),
            changed: Condvar::new(),
        }
    }

    pub fn run(&self, first_to_last: Vec<Root<C::Mark>>, threads: usize) {
        self.waiting()
            .folders
            .extend(first_to_last.into_iter().rev().map(|root| Folder {
                place: Place::Path(root.path),
                mark: root.mark,
            }));
        thread::scope(|scope| {
            for _ in 1..threads {
                scope.spawn(|| self.read_until_done());
            }
            self.read_until_done();
        });
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting<C::Mark>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn most_at_once(&self) -> usize {
        self.most_threads.load(Ordering::Relaxed).max(1)
    }

    fn read_until_done(&self) {
        while let Some(folder) = self.next() {
            let inside = self.read(folder);
            let mut waiting = self.waiting();
            waiting.folders.extend(inside);
            waiting.being_read -= 1;
            let is_done = waiting.folders.is_empty() && waiting.being_read == 0;
            let others = self.most_at_once().saturating_sub(waiting.being_read + 1);
            let wanted = waiting.folders.len().saturating_sub(1).min(others);
            drop(waiting);
            if is_done {
                self.changed.notify_all();
            }
            for _ in 0..wanted {
                self.changed.notify_one();
            }
        }
    }

    fn next(&self) -> Option<Folder<C::Mark>> {
        let mut waiting = self.waiting();
        loop {
            let is_done = waiting.folders.is_empty() && waiting.being_read == 0;
            if is_done || self.stop.is_set() {
                self.changed.notify_all();
                return None;
            }
            if waiting.being_read < self.most_at_once()
                && let Some(folder) = waiting.folders.pop()
            {
                waiting.being_read += 1;
                return Some(folder);
            }
            waiting = self
                .changed
                .wait_timeout(waiting, LOOK_AT_THE_LIMIT_EVERY)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn read(&self, folder: Folder<C::Mark>) -> Vec<Folder<C::Mark>> {
        let Folder { place, mut mark } = folder;
        let inside = match opened(&place) {
            Ok(fd) => self.read_inside(&Arc::new(fd), &mut mark),
            Err(Errno::NOENT) => Vec::new(),
            Err(_) => {
                self.counter.unreadable(&mut mark);
                Vec::new()
            }
        };
        self.counter.closed(mark);
        inside
    }

    fn read_inside(&self, folder: &Arc<OwnedFd>, mark: &mut C::Mark) -> Vec<Folder<C::Mark>> {
        let Some(names) = names_in(folder.as_fd()) else {
            self.counter.unreadable(mark);
            return Vec::new();
        };
        self.counter.opened(mark, folder.as_fd(), &names);
        let mut inside = Vec::new();
        for name in names {
            if self.stop.is_set() {
                break;
            }
            if self.counter.avoids(mark, &name) {
                continue;
            }
            let stat = match rustix::fs::statat(folder, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW)
            {
                Ok(stat) => stat,
                Err(Errno::NOENT) => continue,
                Err(_) => {
                    self.counter.unreadable(mark);
                    continue;
                }
            };
            let Some(mark) = self.counter.found(mark, &name, &stat) else {
                continue;
            };
            debug_assert!(is_folder(&stat), "only a folder has an inside");
            inside.push(Folder {
                place: Place::Inside {
                    parent: Arc::clone(folder),
                    name,
                    stat: Box::new(stat),
                },
                mark,
            });
        }
        inside
    }
}

fn opened(place: &Place) -> Result<OwnedFd, Errno> {
    match place {
        Place::Path(path) => rustix::fs::open(path, FOLDER_FLAGS, Mode::empty()),
        Place::Inside { parent, name, stat } => open_folder(parent.as_fd(), name, stat),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use super::*;

    #[derive(Default)]
    struct Names {
        found: Mutex<Vec<String>>,
        most_at_once: AtomicUsize,
        at_once: AtomicUsize,
        stop_after: Option<usize>,
        stop: StopFlag,
    }

    impl FolderCounter for Names {
        type Mark = ();

        fn opened(&self, (): &mut (), _folder: BorrowedFd<'_>, _names: &[CString]) {
            let now = self.at_once.fetch_add(1, Ordering::Relaxed) + 1;
            self.most_at_once.fetch_max(now, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(1));
        }

        fn avoids(&self, (): &(), name: &CStr) -> bool {
            name == c"avoided"
        }

        fn found(&self, (): &mut (), name: &CStr, stat: &Stat) -> Option<()> {
            let mut found = self.found.lock().unwrap();
            found.push(name.to_string_lossy().into_owned());
            if self.stop_after == Some(found.len()) {
                self.stop.set();
            }
            is_folder(stat).then_some(())
        }

        fn unreadable(&self, (): &mut ()) {}

        fn closed(&self, (): ()) {
            self.at_once.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mars-shared-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        for folder in 0..40 {
            let inner = root.join(format!("{folder}/inner"));
            fs::create_dir_all(&inner).unwrap();
            fs::write(inner.join("leaf"), "x").unwrap();
        }
        fs::create_dir(root.join("avoided")).unwrap();
        symlink(&root, root.join("back")).unwrap();
        root
    }

    fn walked(root: &Path, names: &Names, threads: usize) -> usize {
        let roots = vec![Root {
            path: root.to_path_buf(),
            mark: (),
        }];
        SharedWalk::new(names, &names.stop, &AtomicUsize::new(threads)).run(roots, 4);
        names.found.lock().unwrap().len()
    }

    #[test]
    fn several_threads_find_every_entry_once_and_follow_no_link() {
        let root = tree("once");
        let names = Names::default();
        assert_eq!(walked(&root, &names, 4), 40 * 3 + 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_more_folders_are_read_at_once_than_the_limit_says() {
        let root = tree("limit");
        let names = Names::default();
        walked(&root, &names, 1);
        assert_eq!(names.most_at_once.load(Ordering::Relaxed), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_stop_ends_the_walk() {
        let root = tree("stop");
        let names = Names {
            stop_after: Some(10),
            ..Names::default()
        };
        assert!(walked(&root, &names, 4) < 20);
        fs::remove_dir_all(&root).unwrap();
    }
}
