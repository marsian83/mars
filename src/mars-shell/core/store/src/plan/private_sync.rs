use std::env;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use mars_fetch::http::HttpErr;
use mars_fetch::http::Request;
use thiserror::Error;

use crate::pacman::PACMAN_DB_FOLDER;
use crate::pacman::configured_repos;

const MIRRORLIST: &str = "/etc/pacman.d/mirrorlist";
const SERVER_KEY: &str = "Server";
const REPO_VARIABLE: &str = "$repo";
const ARCH_VARIABLE: &str = "$arch";
const DB_FOLDER: &str = "mars/store";
const SYNC_FOLDER: &str = "sync";
const LOCAL_FOLDER: &str = "local";
const DB_SUFFIX: &str = ".db";
const PART_EXTENSION: &str = "db.part";
const AGENT: &str = "mars-store/1.0";
const DOWNLOAD_WITHIN: Duration = Duration::from_mins(3);
const MAX_DB_BYTES: u64 = 64 * 1024 * 1024;
const NOT_MODIFIED: u16 = 304;
const FRESH_FOR: Duration = Duration::from_mins(5);

#[derive(Debug, Error)]
pub(crate) enum SyncError {
    #[error("{doing} {}: {source}", path.display())]
    Io {
        doing: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("{MIRRORLIST} names no Server")]
    NoMirror,
    #[error("listing pacman's repositories: {0}")]
    Repos(io::Error),
    #[error("offline")]
    Offline,
    #[error("downloading {repo}{DB_SUFFIX}: {source}")]
    Download { repo: String, source: HttpErr },
}

pub(super) struct PrivateSync {
    db_path: PathBuf,
    refreshed_at: Option<Instant>,
}

impl PrivateSync {
    #[must_use]
    pub(super) fn in_cache() -> PrivateSync {
        PrivateSync {
            db_path: super::user_folder("XDG_CACHE_HOME", ".cache").join(DB_FOLDER),
            refreshed_at: None,
        }
    }

    #[must_use]
    pub(super) fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub(super) fn linked_to_local(&self) -> Result<(), SyncError> {
        let link = self.db_path.join(LOCAL_FOLDER);
        let local = Path::new(PACMAN_DB_FOLDER).join(LOCAL_FOLDER);
        if fs::read_link(&link).is_ok_and(|target| target == local) {
            return Ok(());
        }
        fs::create_dir_all(&self.db_path).map_err(failed("making", &self.db_path))?;
        if fs::symlink_metadata(&link).is_ok() {
            fs::remove_file(&link).map_err(failed("replacing", &link))?;
        }
        symlink(&local, &link).map_err(failed("linking", &link))
    }

    pub(super) fn refreshed(&mut self) -> Result<(), SyncError> {
        if self.refreshed_at.is_some_and(|at| at.elapsed() < FRESH_FOR) {
            return Ok(());
        }
        self.linked_to_local()?;
        let sync = self.db_path.join(SYNC_FOLDER);
        fs::create_dir_all(&sync).map_err(failed("making", &sync))?;
        let mirrorlist = read(Path::new(MIRRORLIST))?;
        let server = first_server(&mirrorlist).ok_or(SyncError::NoMirror)?;
        let repos = configured_repos().map_err(SyncError::Repos)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(failed("starting downloads into", &sync))?;
        for repo in &repos {
            let url = repo_db_url(server, repo);
            let copy = sync.join(format!("{repo}{DB_SUFFIX}"));
            runtime.block_on(downloaded_if_changed(repo, &url, &copy))?;
        }
        self.refreshed_at = Some(Instant::now());
        Ok(())
    }
}

fn read(path: &Path) -> Result<String, SyncError> {
    fs::read_to_string(path).map_err(failed("reading", path))
}

fn failed(doing: &'static str, path: &Path) -> impl Fn(io::Error) -> SyncError {
    let path = path.to_path_buf();
    move |source| SyncError::Io {
        doing,
        path: path.clone(),
        source,
    }
}

fn first_server(mirrorlist: &str) -> Option<&str> {
    mirrorlist.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == SERVER_KEY).then(|| value.trim())
    })
}

fn repo_db_url(server: &str, repo: &str) -> String {
    let folder = server
        .replace(REPO_VARIABLE, repo)
        .replace(ARCH_VARIABLE, env::consts::ARCH);
    format!("{}/{repo}{DB_SUFFIX}", folder.trim_end_matches('/'))
}

async fn downloaded_if_changed(repo: &str, url: &str, copy: &Path) -> Result<(), SyncError> {
    let part = copy.with_extension(PART_EXTENSION);
    let saved = Request::new(url, AGENT)
        .within(DOWNLOAD_WITHIN)
        .up_to(MAX_DB_BYTES)
        .unless_unchanged_since(copy)
        .save(&part)
        .await;
    match saved {
        Ok(()) => fs::rename(&part, copy).map_err(failed("moving in", copy)),
        Err(HttpErr::Status(NOT_MODIFIED)) => Ok(()),
        Err(HttpErr::Offline(_)) => Err(SyncError::Offline),
        Err(source) => Err(SyncError::Download {
            repo: repo.to_string(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_server_line_of_the_mirrorlist_names_each_repo_db() {
        let mirrorlist = concat!(
            "## India\n#Server = https://commented.example/$repo/os/$arch\n\n",
            "Server = http://mirror.example/archlinux/$repo/os/$arch\n",
            "Server = https://second.example/$repo/os/$arch\n",
        );
        let server = first_server(mirrorlist).unwrap();
        assert_eq!(
            repo_db_url(server, "extra"),
            format!(
                "http://mirror.example/archlinux/extra/os/{}/extra.db",
                env::consts::ARCH
            )
        );
        assert_eq!(first_server("# no servers\n"), None);
    }
}
