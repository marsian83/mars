use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::places::Layout;
use super::plan::SameDisk;

const LARGEST_TEXT: u64 = 1_000_000;
const MOST_FILES: usize = 20_000;
const IN_HOME: [&str; 19] = [
    ".local/bin",
    "bin",
    ".cargo/bin",
    ".config/systemd/user",
    ".config/autostart",
    ".config/hypr",
    ".config/environment.d",
    ".config/tmux",
    ".config/zsh",
    ".oh-my-zsh/custom",
    ".config/fish/functions",
    ".config/fish/conf.d",
    ".local/share/applications",
    ".local/lib/node_modules",
    ".npm-global/lib/node_modules",
    ".npm-packages/lib/node_modules",
    ".bun/install/global/node_modules",
    ".config/yarn/link",
    ".config/yarn/global/node_modules",
];
const OF_THE_SYSTEM: [&str; 4] = [
    "etc/systemd/system",
    "usr/local/bin",
    "usr/local/lib/node_modules",
    "usr/lib/node_modules",
];
const IN_EACH_OF_THESE: [(&str, &str); 6] = [
    (".config/hypr", ""),
    (".oh-my-zsh/custom", ""),
    (".local/share/jupyter/kernels", ""),
    (".nvm/versions/node", "lib/node_modules"),
    (".config/nvm/versions/node", "lib/node_modules"),
    (".local/share/pnpm/global", "node_modules"),
];
const ASSISTANT: &str = ".claude.json";
const ITS_SERVERS: &str = "mcpServers";
const LARGEST_OF_THE_ASSISTANT: u64 = 50_000_000;
const SETTINGS_OF_APPS: [&str; 12] = [
    ".tmux.conf",
    ".gitconfig",
    ".config/git/config",
    ".ssh/config",
    ".pm2/dump.pm2",
    ".codex/config.toml",
    ".gemini/settings.json",
    ".config/Claude/claude_desktop_config.json",
    ".cursor/mcp.json",
    ".config/Code/User/mcp.json",
    ".config/Code/User/settings.json",
    ".config/zed/settings.json",
];
pub(super) const READ_BY_SHELLS: [&str; 9] = [
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".bash_aliases",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".config/fish/config.fish",
    ".config/zsh/.zshrc",
];
const WRITTEN_SPACES: [&[u8]; 2] = [b"\\x20", b"\\ "];
const FOLDERS_OF_UNITS: [&str; 2] = [".wants", ".d"];
const PACKAGES_OF_ONE_MAKER: &[u8] = b"@";

struct Search<'run> {
    disk: &'run SameDisk,
    texts: Vec<Vec<u8>>,
}

pub(super) struct ReliedOn {
    home: PathBuf,
    texts: Vec<Vec<u8>>,
}

impl ReliedOn {
    #[must_use]
    pub(super) fn read(layout: &Layout, disk: &SameDisk) -> ReliedOn {
        let mut search = Search {
            disk,
            texts: Vec::new(),
        };
        for file in READ_BY_SHELLS.iter().chain(&SETTINGS_OF_APPS) {
            search.look_at(&layout.home.join(file));
        }
        search.look_at_servers(&layout.home.join(ASSISTANT));
        let one_deeper = IN_EACH_OF_THESE.iter().flat_map(|(folders, inside)| {
            let folders = search.entries(&layout.home.join(folders));
            folders.into_iter().map(move |folder| folder.join(inside))
        });
        let one_deeper: Vec<PathBuf> = one_deeper.collect();
        let folders = IN_HOME
            .iter()
            .map(|folder| layout.home.join(folder))
            .chain(OF_THE_SYSTEM.iter().map(|folder| layout.root.join(folder)))
            .chain(one_deeper);
        for folder in folders {
            search.look_through(&folder);
        }
        ReliedOn {
            home: layout.home.clone(),
            texts: search.texts,
        }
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
}

impl Search<'_> {
    fn look_through(&mut self, folder: &Path) {
        for entry in self.entries(folder) {
            if entry.file_name().is_some_and(holds_more_of_the_same) {
                for inner in self.entries(&entry) {
                    self.look_at(&inner);
                }
            } else {
                self.look_at(&entry);
            }
        }
    }

    fn look_at(&mut self, path: &Path) {
        if let Ok(target) = fs::read_link(path) {
            self.texts.push(target.as_os_str().as_bytes().to_vec());
        }
        let Some(real) = self.disk.real_path(path) else {
            return;
        };
        self.texts
            .extend(text_of(&real, LARGEST_TEXT).map(with_plain_spaces));
        if real != path {
            self.texts.push(real.as_os_str().as_bytes().to_vec());
        }
    }

    fn look_at_servers(&mut self, settings: &Path) {
        let text = self
            .disk
            .real_path(settings)
            .and_then(|real| text_of(&real, LARGEST_OF_THE_ASSISTANT));
        let settings = text.and_then(|text| serde_json::from_slice::<Value>(&text).ok());
        if let Some(settings) = settings {
            servers_in(&settings, &mut self.texts);
        }
    }

    fn entries(&self, folder: &Path) -> Vec<PathBuf> {
        let folder = self.disk.real_path(folder);
        let entries = folder.and_then(|folder| fs::read_dir(folder).ok());
        let entries = entries.into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).take(MOST_FILES).collect()
    }
}

fn holds_more_of_the_same(name: &OsStr) -> bool {
    let name = name.as_bytes();
    name.starts_with(PACKAGES_OF_ONE_MAKER)
        || FOLDERS_OF_UNITS
            .iter()
            .any(|end| name.ends_with(end.as_bytes()))
}

fn servers_in(settings: &Value, texts: &mut Vec<Vec<u8>>) {
    let Value::Object(settings) = settings else {
        return;
    };
    for (name, inside) in settings {
        if name == ITS_SERVERS {
            words_in(inside, texts);
        } else {
            servers_in(inside, texts);
        }
    }
}

fn words_in(settings: &Value, texts: &mut Vec<Vec<u8>>) {
    match settings {
        Value::String(word) => texts.push(with_plain_spaces(word.clone().into_bytes())),
        Value::Array(several) => {
            for inside in several {
                words_in(inside, texts);
            }
        }
        Value::Object(named) => {
            for (name, inside) in named {
                texts.push(name.clone().into_bytes());
                words_in(inside, texts);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn text_of(path: &Path, largest: u64) -> Option<Vec<u8>> {
    let known = fs::symlink_metadata(path).ok()?;
    if !known.is_file() || known.len() > largest {
        return None;
    }
    let mut text = Vec::new();
    let file = File::open(path).ok()?;
    file.take(largest).read_to_end(&mut text).ok()?;
    (!text.contains(&0)).then_some(text)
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
    fn an_assistants_servers_count_and_the_projects_it_was_opened_in_do_not() {
        let settings = serde_json::json!({
            "projects": {
                "/home/alice/dev/opened": {
                    "mcpServers": {"notes": {"args": ["/home/alice/dev/served/build/index.js"]}},
                },
            },
        });
        let mut texts = Vec::new();
        servers_in(&settings, &mut texts);
        let relied_on = ReliedOn {
            home: PathBuf::from("/home/alice"),
            texts,
        };
        assert!(relied_on.some_program_is_in(Path::new("/home/alice/dev/served")));
        assert!(!relied_on.some_program_is_in(Path::new("/home/alice/dev/opened")));
    }

    #[test]
    fn a_project_outside_home_goes_by_its_whole_path() {
        let relied_on = relied_on(&["/srv/bot/.venv/bin/python"]);
        assert!(relied_on.some_program_is_in(Path::new("/srv/bot")));
        assert!(!relied_on.some_program_is_in(Path::new("/srv/other")));
    }
}
