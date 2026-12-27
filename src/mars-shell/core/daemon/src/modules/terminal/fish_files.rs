use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::shell::Shell;
use crate::util::atomic_file::placed;
use crate::util::xdg;

const MARKER: &str = "# Written by Mars from Settings > Terminal. Edits are overwritten.";
const PROMPT_FILE: &str = "fish/vendor_functions.d/fish_prompt.fish";
const SUGGESTIONS_FILE: &str = "fish/vendor_conf.d/mars-terminal.fish";
const SUGGESTIONS_OFF: &str = "set -g fish_autosuggestion_enabled 0\n";

#[derive(Debug, Error)]
pub(super) enum FishFileError {
    #[error("{} wasn't written by Mars, so it stays as it is", .0.display())]
    NotOurs(PathBuf),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
}

pub(super) fn prompt_follows(id: &str, fish_default: &str) -> Result<(), FishFileError> {
    let body = (id != fish_default).then(|| prompt_body(id));
    follows(&xdg::data().join(PROMPT_FILE), body.as_deref())
}

pub(super) fn suggestions_follow(on: bool, login: &Shell) -> Result<(), FishFileError> {
    let is_fish = *login == Shell::Fish;
    let body = (!on && is_fish).then_some(SUGGESTIONS_OFF);
    match follows(&xdg::data().join(SUGGESTIONS_FILE), body) {
        Err(FishFileError::NotOurs(_)) if !is_fish => Ok(()),
        followed => followed,
    }
}

fn prompt_body(id: &str) -> String {
    format!(
        "status get-file prompts/{id}.fish 2>/dev/null | source\n\
         functions -q fish_prompt; or status get-file functions/fish_prompt.fish | source\n"
    )
}

fn follows(file: &Path, body: Option<&str>) -> Result<(), FishFileError> {
    let io_error = |source| FishFileError::Io {
        path: file.to_path_buf(),
        source,
    };
    if !is_ours_or_missing(file).map_err(io_error)? {
        return Err(FishFileError::NotOurs(file.to_path_buf()));
    }
    let text = body.map(|body| format!("{MARKER}\n{body}"));
    placed(file, text.as_deref()).map_err(io_error)?;
    Ok(())
}

fn is_ours_or_missing(file: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Ok(false);
    }
    Ok(fs::read(file)?.split(|byte| *byte == b'\n').next() == Some(MARKER.as_bytes()))
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[test]
    fn only_a_file_that_starts_with_our_line_is_replaced_or_removed() {
        let folder = env::temp_dir().join(format!("mars-terminal-fish-{}", process::id()));
        let file = folder.join("fish_prompt.fish");
        follows(&file, Some("one\n")).unwrap();
        follows(&file, Some("two\n")).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!("{MARKER}\ntwo\n")
        );
        follows(&file, None).unwrap();
        assert!(!file.exists());
        fs::write(&file, "function fish_prompt; end\n").unwrap();
        assert!(matches!(
            follows(&file, Some("one\n")),
            Err(FishFileError::NotOurs(_))
        ));
        assert!(matches!(
            follows(&file, None),
            Err(FishFileError::NotOurs(_))
        ));
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "function fish_prompt; end\n"
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
