use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use super::places::Layout;

const LARGEST_TEXT: u64 = 1_000_000;
const MOST_FILES: usize = 20_000;
const IN_HOME: [&str; 10] = [
    ".local/bin",
    "bin",
    ".cargo/bin",
    ".config/systemd/user",
    ".config/autostart",
    ".config/hypr",
    ".local/share/applications",
    ".local/lib/node_modules",
    ".npm-global/lib/node_modules",
    ".npm-packages/lib/node_modules",
];
const OF_THE_SYSTEM: [&str; 4] = [
    "etc/systemd/system",
    "usr/local/bin",
    "usr/local/lib/node_modules",
    "usr/lib/node_modules",
];
const NODE_VERSIONS: &str = ".nvm/versions/node";
const NODE_MODULES: &str = "lib/node_modules";
const READ_BY_SHELLS: [&str; 8] = [
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".config/fish/config.fish",
    ".config/zsh/.zshrc",
];
const WRITTEN_SPACES: [&[u8]; 2] = [b"\\x20", b"\\ "];
const FOLDERS_OF_UNITS: [&str; 2] = [".wants", ".d"];

pub(super) struct ReliedOn {
    home: PathBuf,
    texts: Vec<Vec<u8>>,
}

impl ReliedOn {
    #[must_use]
    pub(super) fn read(layout: &Layout) -> ReliedOn {
        let mut relied_on = ReliedOn {
            home: layout.home.clone(),
            texts: Vec::new(),
        };
        for file in READ_BY_SHELLS {
            relied_on.look_at(&layout.home.join(file));
        }
        let nodes = entries(&layout.home.join(NODE_VERSIONS));
        let folders = IN_HOME
            .iter()
            .map(|folder| layout.home.join(folder))
            .chain(OF_THE_SYSTEM.iter().map(|folder| layout.root.join(folder)))
            .chain(nodes.map(|version| version.join(NODE_MODULES)));
        for folder in folders {
            relied_on.look_through(&folder);
        }
        relied_on
    }

    #[must_use]
    pub(super) fn some_program_is_in(&self, project: &Path) -> bool {
        let (name, begins_at_a_folder) = match project.strip_prefix(&self.home) {
            Ok(inside) => (inside, true),
            Err(_) => (project, false),
        };
        let name = name.as_os_str().as_bytes();
        name.is_empty()
            || self
                .texts
                .iter()
                .any(|text| is_named_in(text, name, begins_at_a_folder))
    }

    fn look_through(&mut self, folder: &Path) {
        for entry in entries(folder) {
            let holds_units = entry
                .file_name()
                .is_some_and(|name| ends_with_one_of(name, &FOLDERS_OF_UNITS));
            if holds_units {
                for inner in entries(&entry) {
                    self.look_at(&inner);
                }
            } else {
                self.look_at(&entry);
            }
        }
    }

    fn look_at(&mut self, path: &Path) {
        if let Ok(target) = fs::read_link(path) {
            self.texts.push(target.into_os_string().into_vec());
        } else if let Some(text) = text_of(path) {
            self.texts.push(text);
        }
    }
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).take(MOST_FILES)
}

fn ends_with_one_of(name: &OsStr, ends: &[&str]) -> bool {
    let name = name.as_bytes();
    ends.iter().any(|end| name.ends_with(end.as_bytes()))
}

fn text_of(path: &Path) -> Option<Vec<u8>> {
    let known = fs::symlink_metadata(path).ok()?;
    if !known.is_file() || known.len() > LARGEST_TEXT {
        return None;
    }
    let mut text = Vec::new();
    let file = File::open(path).ok()?;
    file.take(LARGEST_TEXT).read_to_end(&mut text).ok()?;
    (!text.contains(&0)).then(|| with_plain_spaces(text))
}

fn with_plain_spaces(text: Vec<u8>) -> Vec<u8> {
    if !text.contains(&b'\\') {
        return text;
    }
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text.as_slice();
    while let Some(first) = rest.first() {
        if let Some(space) = WRITTEN_SPACES.iter().find(|space| rest.starts_with(space)) {
            plain.push(b' ');
            rest = &rest[space.len()..];
        } else {
            plain.push(*first);
            rest = &rest[1..];
        }
    }
    plain
}

fn is_named_in(text: &[u8], name: &[u8], begins_at_a_folder: bool) -> bool {
    let goes_on = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_.".contains(byte);
    text.windows(name.len()).enumerate().any(|(at, window)| {
        let begins = !begins_at_a_folder || (at > 0 && text[at - 1] == b'/');
        window == name && begins && !text.get(at + name.len()).is_some_and(goes_on)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relied_on(texts: &[&str]) -> ReliedOn {
        ReliedOn {
            home: PathBuf::from("/home/alice"),
            texts: texts
                .iter()
                .map(|text| with_plain_spaces(text.as_bytes().to_vec()))
                .collect(),
        }
    }

    #[test]
    fn a_project_is_relied_on_however_its_path_is_written() {
        let project = Path::new("/home/alice/dev/my tool");
        for text in [
            "/home/alice/dev/my tool/target/release/tool",
            "../../dev/my tool/target/release/tool",
            "ExecStart=%h/dev/my\\x20tool/.venv/bin/python run.py",
            "alias t=~/dev/my\\ tool/run",
            "export TOOL=\"$HOME/dev/my tool\"",
        ] {
            assert!(relied_on(&[text]).some_program_is_in(project), "{text}");
        }
        for text in [
            "/home/alice/dev/my toolbox/run",
            "/home/alice/olddev/my tool/run",
            "dev",
            "",
        ] {
            assert!(!relied_on(&[text]).some_program_is_in(project), "{text}");
        }
    }

    #[test]
    fn a_project_outside_home_goes_by_its_whole_path() {
        let relied_on = relied_on(&["/srv/bot/.venv/bin/python"]);
        assert!(relied_on.some_program_is_in(Path::new("/srv/bot")));
        assert!(!relied_on.some_program_is_in(Path::new("/srv/other")));
    }
}
