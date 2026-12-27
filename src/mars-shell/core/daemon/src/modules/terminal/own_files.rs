use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::util::inotify::{Inotify, dir_changes};
use crate::util::xdg;
use crate::util::zsh_setup::ZSHRC;

const GHOSTTY_FOLDER: &str = "ghostty";
const GHOSTTY_CONFIGS: [&str; 2] = ["config", "config.ghostty"];

pub(super) struct OwnFiles {
    pub(super) ghostty: Vec<PathBuf>,
    ghostty_folder: PathBuf,
    zshrc: PathBuf,
}

impl OwnFiles {
    pub(super) fn in_home() -> OwnFiles {
        let folder = xdg::config().join(GHOSTTY_FOLDER);
        OwnFiles {
            ghostty: GHOSTTY_CONFIGS.map(|name| folder.join(name)).to_vec(),
            ghostty_folder: folder,
            zshrc: xdg::home().join(ZSHRC),
        }
    }
}

pub(super) struct Watched {
    inotify: Inotify,
    names: Vec<OsString>,
}

impl Watched {
    pub(super) fn start(files: &OwnFiles) -> Option<Watched> {
        let inotify = Inotify::new()
            .inspect_err(|error| log::warn!("terminal: watching your files: {error}"))
            .ok()?;
        let mut names = Vec::new();
        watch(&inotify, &files.ghostty_folder, &mut names);
        for file in files.ghostty.iter().chain([&files.zshrc]) {
            watch(&inotify, file, &mut names);
            if let Ok(linked) = fs::canonicalize(file)
                && linked != *file
            {
                watch(&inotify, &linked, &mut names);
            }
        }
        Some(Watched { inotify, names })
    }

    pub(super) async fn touched(&self) {
        loop {
            match self.inotify.events().await {
                Ok(events) => {
                    let ours = events.iter().any(|event| {
                        event
                            .name
                            .as_ref()
                            .is_none_or(|name| self.names.contains(name))
                    });
                    if ours {
                        return;
                    }
                }
                Err(error) => {
                    log::warn!("terminal: watching your files: {error}");
                    return std::future::pending().await;
                }
            }
        }
    }
}

fn watch(inotify: &Inotify, file: &Path, names: &mut Vec<OsString>) {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return;
    };
    if inotify.add(folder, dir_changes()).is_ok() {
        names.push(name.to_os_string());
    }
}
