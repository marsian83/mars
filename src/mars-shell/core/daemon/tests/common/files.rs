use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::{Role, ToCore, topic};
use serde_json::Value;

use super::{Core, GIVES_UP_AFTER};

pub const JOBS: &str = "fileops.jobs";
const RUNTIME: &str = "run";

pub struct Tree {
    pub root: PathBuf,
    pub home: PathBuf,
}

impl Tree {
    #[must_use]
    pub fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("mars-files-{}-{name}", std::process::id()));
        super::remove_dir_if_present(&root);
        fs::create_dir_all(root.join(RUNTIME)).unwrap();
        let home = root.join("home");
        for dir in [
            "Documents",
            "Downloads",
            "Pictures/Screenshots",
            ".config/gtk-3.0",
            ".local/share",
            ".cache",
        ] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        fs::write(
            home.join(".config/user-dirs.dirs"),
            "XDG_DOCUMENTS_DIR=\"$HOME/Documents\"\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\nXDG_PICTURES_DIR=\"$HOME/Pictures\"\n",
        )
        .unwrap();
        Tree { root, home }
    }

    #[must_use]
    pub fn core(&self, extra: &[&str]) -> Core {
        self.core_with_modules("files", extra, &[])
    }

    #[must_use]
    pub fn core_with_modules(&self, modules: &str, extra: &[&str], env: &[(&str, &str)]) -> Core {
        let home = self.home.to_string_lossy().into_owned();
        let config = self.home.join(".config").to_string_lossy().into_owned();
        let data = self
            .home
            .join(".local/share")
            .to_string_lossy()
            .into_owned();
        let cache = self.home.join(".cache").to_string_lossy().into_owned();
        let runtime = self.root.join(RUNTIME).to_string_lossy().into_owned();
        let mut args = vec!["--modules", modules];
        args.extend_from_slice(extra);
        let mut vars = vec![
            ("HOME", home.as_str()),
            ("XDG_CONFIG_HOME", config.as_str()),
            ("XDG_DATA_HOME", data.as_str()),
            ("XDG_CACHE_HOME", cache.as_str()),
            ("XDG_RUNTIME_DIR", runtime.as_str()),
            ("XDG_DATA_DIRS", "/usr/share"),
            ("USER", "nobody-here"),
        ];
        vars.retain(|(name, _)| !env.iter().any(|(given, _)| given == name));
        vars.extend_from_slice(env);
        Core::start_with(&args, &vars)
    }

    #[must_use]
    pub fn folder(&self, name: &str) -> PathBuf {
        let folder = self.home.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        super::remove_dir_if_present(&self.root);
    }
}

#[must_use]
pub fn folder_topic(order: &str, hidden: &str, filter: &str, path: &Path) -> String {
    topic::join(
        "files.folder",
        &[order, hidden, filter, &path.to_string_lossy()],
    )
}

pub struct Watcher {
    pub client: Client,
    mirror: Mirror,
}

impl Watcher {
    #[must_use]
    pub fn new(core: &Core, role: Role) -> Watcher {
        Watcher {
            client: core.client(role),
            mirror: Mirror::new(),
        }
    }

    pub fn follow(&mut self, topic: &str) {
        self.client.sub(&[topic]).unwrap().unwrap();
    }

    #[track_caller]
    pub fn until(
        &mut self,
        topic: &str,
        within: Duration,
        mut holds: impl FnMut(&Value) -> bool,
    ) -> Value {
        if let Some(value) = self.mirror.get(topic).filter(|value| holds(value)) {
            return value.clone();
        }
        let deadline = std::time::Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(
                !left.is_zero(),
                "{topic} never got there: {:?}",
                self.mirror.get(topic)
            );
            let Some(msg) = self.client.recv_timeout(left).unwrap() else {
                continue;
            };
            let changed = self.mirror.apply(&msg).unwrap();
            if changed.as_deref() == Some(topic)
                && let Some(value) = self.mirror.get(topic).filter(|value| holds(value))
            {
                return value.clone();
            }
        }
    }

    #[track_caller]
    pub fn job_ended(&mut self, verb: &str, args: Value) -> Value {
        if self.mirror.get(JOBS).is_none() {
            self.follow(JOBS);
        }
        let started = self.client.call(verb, args).unwrap().unwrap();
        self.ended(&started["job"])
    }

    #[track_caller]
    pub fn ended(&mut self, job: &Value) -> Value {
        let rows = self.until(JOBS, GIVES_UP_AFTER, |rows| ended_row(rows, job).is_some());
        ended_row(&rows, job).unwrap().clone()
    }

    #[must_use]
    pub fn names(&mut self, topic: &str, within: Duration, wanted: &[&str]) -> Vec<String> {
        let rows = self.until(topic, within, |rows| row_names(rows) == wanted);
        row_names(&rows)
    }
}

#[track_caller]
pub fn trashed(core: &Core, paths: &Value) {
    let mut watcher = Watcher::new(core, Role::Ctl);
    let row = watcher.job_ended("fileops.trash", serde_json::json!({"paths": paths}));
    assert_eq!(row["phase"], "done", "{row}");
}

fn ended_row<'rows>(rows: &'rows Value, job: &Value) -> Option<&'rows Value> {
    rows.as_array()?
        .iter()
        .find(|row| row["id"] == *job && !row["ended"].is_null())
}

#[must_use]
pub fn row_names(rows: &Value) -> Vec<String> {
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["name"].as_str().map(str::to_string))
        .collect()
}

#[must_use]
pub fn inotify_watches(pid: u32) -> usize {
    let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        return 0;
    };
    fds.flatten()
        .filter(|fd| {
            fs::read_link(fd.path())
                .is_ok_and(|target| target.to_string_lossy() == "anon_inode:inotify")
        })
        .map(|fd| {
            let info = fs::read_to_string(format!(
                "/proc/{pid}/fdinfo/{}",
                fd.file_name().to_string_lossy()
            ))
            .unwrap_or_default();
            info.lines()
                .filter(|line| line.starts_with("inotify "))
                .count()
        })
        .sum()
}

#[must_use]
pub fn inotify_fds(pid: u32) -> usize {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .map(|fds| {
            fds.flatten()
                .filter(|fd| {
                    fs::read_link(fd.path())
                        .is_ok_and(|target| target.to_string_lossy() == "anon_inode:inotify")
                })
                .count()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn ask(client: &mut Client, id: &str, args: Value) -> String {
    client
        .send(&ToCore::Cmd {
            id: Some(id.to_string()),
            verb: "files.pick".into(),
            args,
        })
        .unwrap();
    id.to_string()
}
