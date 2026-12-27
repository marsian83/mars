use std::fs;
use std::path::{Path, PathBuf};

use super::ghostty_values::shown_config;
use super::own_files::OwnFiles;
use crate::util::xdg;

const LOADS: &str = "config-file";
const FONT: &str = "font-family";
const PROMPT_FEATURES: &str = "shell-integration-features";
const PROMPT_CHANGES: &str = "shell-integration";
const NONE: &str = "none";
const CURSOR_FEATURE: &str = "cursor";
const NO_CURSOR_FEATURE: &str = "no-cursor";
const OUR_CONFIG: &str = "share/mars/ghostty/config";

pub(super) struct OwnGhostty {
    config: PathBuf,
    loads_ours: bool,
    own_font: bool,
}

pub(super) struct Loaded {
    pub(super) config: PathBuf,
    pub(super) own_font: bool,
    pub(super) line_for_our_cursor: Option<String>,
    files: Files,
}

enum Files {
    Ours,
    Only(Vec<PathBuf>),
}

impl Loaded {
    pub(super) fn has(&self, file: &Path) -> bool {
        match &self.files {
            Files::Ours => true,
            Files::Only(files) => files.iter().any(|loaded| are_one(loaded, file)),
        }
    }
}

impl OwnGhostty {
    pub(super) fn read(files: &OwnFiles) -> Option<OwnGhostty> {
        let configs: Vec<(&PathBuf, String)> = files
            .ghostty
            .iter()
            .filter_map(|file| Some((file, fs::read_to_string(file).ok()?)))
            .collect();
        let last_with_text = configs.iter().rfind(|(_, text)| !text.trim().is_empty());
        let (config, _) = last_with_text.or(configs.first())?;
        Some(OwnGhostty {
            config: (*config).clone(),
            loads_ours: configs.iter().any(|(_, text)| loads_ours(text)),
            own_font: configs
                .iter()
                .filter_map(|(_, text)| own_font(text))
                .next_back()
                .unwrap_or(false),
        })
    }

    pub(super) async fn loaded(self) -> Option<Loaded> {
        let (files, line_for_our_cursor) = if self.loads_ours {
            (Files::Ours, None)
        } else {
            let shown = shown_config().await?;
            (Files::Only(files_in(&shown)), line_for_our_cursor(&shown))
        };
        Some(Loaded {
            config: self.config,
            files,
            own_font: self.own_font,
            line_for_our_cursor,
        })
    }
}

fn loads_ours(config: &str) -> bool {
    files_in(config)
        .iter()
        .any(|file| file.ends_with(OUR_CONFIG) && file.is_file())
}

fn are_one(file: &Path, other: &Path) -> bool {
    file == other || resolved(file).is_some_and(|file| Some(file) == resolved(other))
}

fn resolved(file: &Path) -> Option<PathBuf> {
    let folder = file.parent()?.canonicalize().ok()?;
    Some(folder.join(file.file_name()?))
}

fn values_of<'config>(
    wanted: &'config str,
    config: &'config str,
) -> impl Iterator<Item = &'config str> {
    config.lines().filter_map(move |line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == wanted).then(|| value.trim().trim_matches('"'))
    })
}

fn line_for_our_cursor(shown: &str) -> Option<String> {
    if values_of(PROMPT_CHANGES, shown).last() == Some(NONE) {
        return None;
    }
    let features: Vec<&str> = values_of(PROMPT_FEATURES, shown)
        .last()
        .map(|features| features.split(',').map(str::trim).collect())
        .unwrap_or_default();
    if features.contains(&NO_CURSOR_FEATURE) {
        return None;
    }
    let others = features
        .into_iter()
        .filter(|feature| *feature != CURSOR_FEATURE);
    let wanted: Vec<&str> = [NO_CURSOR_FEATURE].into_iter().chain(others).collect();
    Some(format!("{PROMPT_FEATURES} = {}", wanted.join(",")))
}

fn own_font(config: &str) -> Option<bool> {
    values_of(FONT, config).last().map(|font| !font.is_empty())
}

fn files_in(config: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for value in values_of(LOADS, config) {
        let file = value.trim_start_matches('?');
        if file.is_empty() {
            files.clear();
        } else if let Some(under_home) = file.strip_prefix("~/") {
            files.push(xdg::home().join(under_home));
        } else {
            files.push(PathBuf::from(file.trim_matches('"')));
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ghostty_config_names_the_files_it_loads() {
        let config = "# config-file = /no\nfont-size = 12\nconfig-file = /a\n\
                      config-file = ?\"/b c\"\nconfig-file=\"?/d\"\n";
        assert_eq!(
            files_in(config),
            ["/a", "/b c", "/d"].map(PathBuf::from).to_vec()
        );
    }

    #[test]
    fn the_prompt_leaves_the_cursor_and_keeps_the_other_features() {
        assert_eq!(
            line_for_our_cursor("font-size = 12\n").as_deref(),
            Some("shell-integration-features = no-cursor")
        );
        assert_eq!(
            line_for_our_cursor("shell-integration-features = cursor,sudo,no-title\n").as_deref(),
            Some("shell-integration-features = no-cursor,sudo,no-title")
        );
        assert_eq!(
            line_for_our_cursor("shell-integration-features = no-cursor,sudo\n"),
            None
        );
        assert_eq!(line_for_our_cursor("shell-integration = none\n"), None);
    }

    #[test]
    fn a_font_after_the_last_empty_one_is_kept() {
        assert_eq!(
            own_font("font-family = \"Alpha\"\nfont-size = 12\n"),
            Some(true)
        );
        assert_eq!(own_font("font-family =\nfont-family = Alpha\n"), Some(true));
        assert_eq!(
            own_font("font-family = Alpha\nfont-family = \"\"\n"),
            Some(false)
        );
        assert_eq!(own_font("font-size = 12\n"), None);
    }

    #[test]
    fn an_empty_one_forgets_those_before_it() {
        assert_eq!(
            files_in("config-file = /a\nconfig-file =\nconfig-file = /b\n"),
            [PathBuf::from("/b")]
        );
    }
}
