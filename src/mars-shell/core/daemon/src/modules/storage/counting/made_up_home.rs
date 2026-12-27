use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use super::*;

pub(super) const MB: usize = 1_000_000;
pub(in super::super) const DAY: Duration = Duration::from_hours(24);

pub(in super::super) struct World {
    pub(in super::super) home: PathBuf,
}

impl World {
    pub(in super::super) fn new(name: &str) -> World {
        let home = std::env::temp_dir().join(format!("mars-count-{}-{name}", std::process::id()));
        if home.exists() {
            fs::remove_dir_all(&home).unwrap();
        }
        fs::create_dir_all(home.join(".root/proc")).unwrap();
        World {
            home: fs::canonicalize(home).unwrap(),
        }
    }

    pub(in super::super) fn layout(&self) -> Layout {
        Layout {
            root: self.home.join(".root"),
            home: self.home.clone(),
            config: self.home.join(".config"),
            cache: self.home.join(".cache"),
            data: self.home.join(".local/share"),
            state: self.home.join(".local/state"),
            user_folders: vec![
                (Row::Downloads, self.home.join("Downloads")),
                (Row::Videos, self.home.join("Videos")),
            ],
        }
    }

    pub(in super::super) fn file(&self, path: &str, megabytes: usize) -> PathBuf {
        let file = self.home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, vec![b'x'; megabytes * MB]).unwrap();
        file
    }

    pub(in super::super) fn text(&self, path: &str, text: &str) {
        let file = self.home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
    }

    pub(in super::super) fn runs(&self, name: &str, holds: Option<&Path>) {
        let process = self.home.join(".root/proc/12");
        fs::create_dir_all(process.join("fd")).unwrap();
        fs::write(process.join("comm"), format!("{name}\n")).unwrap();
        if let Some(held) = holds {
            symlink(held, process.join("fd/3")).unwrap();
        }
    }

    pub(in super::super) fn git(&self, folder: &str, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(self.home.join(folder))
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?} {done:?}");
    }

    pub(in super::super) fn project(&self, folder: &str, days_untouched: u32) {
        self.text(&format!("{folder}/Cargo.toml"), "[package]");
        self.text(&format!("{folder}/src/main.rs"), "fn main() {}");
        self.text(
            &format!("{folder}/target/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        );
        self.file(&format!("{folder}/target/debug/app"), 3);
        self.git(folder, &["init", "-q"]);
        self.aged(folder, days_untouched);
    }

    pub(in super::super) fn aged(&self, folder: &str, days: u32) {
        let at = SystemTime::now() - DAY * days;
        aged(&self.home.join(folder), at);
    }

    pub(in super::super) fn counted(&self) -> Count {
        let mut last = None;
        count(&self.layout(), 4, &StopFlag::default(), |count| {
            last = Some(count);
        });
        let last = last.unwrap();
        assert!(last.is_done);
        last
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.home).ok();
    }
}

fn aged(path: &Path, at: SystemTime) {
    if path.is_symlink() {
        return;
    }
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            aged(&entry.unwrap().path(), at);
        }
    }
    let times = fs::FileTimes::new().set_modified(at).set_accessed(at);
    fs::File::open(path).unwrap().set_times(times).unwrap();
}
