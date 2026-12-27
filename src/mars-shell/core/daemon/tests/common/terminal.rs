use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use mars_core_proto::Role;
use mars_core_proto::client::CallError;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

use super::{Core, LONG_WAIT, calls, logging_script, remove_dir_if_present, scratch, until};

const MARS_GHOSTTY: &str = "font-size = 10\ncursor-style = block\ncursor-style-blink = false\n\
                            notify-on-command-finish = unfocused\n\
                            notify-on-command-finish-after = 10s\nconfirm-close-surface = false\n";
const STAND_IN: &str = r#"case "$*" in
"+show-config --default") printf 'font-size = 12\ncursor-style = block\ncursor-style-blink = \ncopy-on-select = primary\nright-click-action = context-menu\nnotify-on-command-finish = never\nnotify-on-command-finish-after = 5s\nconfirm-close-surface = true\n' ;;
"+show-config") cat "$HOME/own-ghostty" "$HOME/.config/mars/theme/ghostty-terminal" 2>/dev/null; true ;;
esac
"#;
const WAITS_FOR_LEAVE: &str = "until [ -e \"$HOME/may-answer\" ]; do sleep 0.05; done\n";
pub const MARKER: &str = "# Written by Mars from Settings > Terminal. Edits are overwritten.\n";
pub const GHOSTTY_FILE: &str = ".config/mars/theme/ghostty-terminal";
pub const BASH_FILE: &str = ".config/mars/theme/bash";
pub const GHOSTTY_BASH_FILE: &str = ".config/mars/theme/ghostty-bash";
pub const SETTINGS: &str = ".config/mars/settings.toml";
pub const FISH_PROMPT: &str = ".local/share/fish/vendor_functions.d/fish_prompt.fish";
pub const FISH_CONF: &str = ".local/share/fish/vendor_conf.d/mars-terminal.fish";

#[derive(Clone, Copy)]
pub enum Ghostty {
    Answers,
    AnswersOnceTold,
    Fails,
    Missing,
}

pub struct Desk {
    folder: PathBuf,
}

impl Desk {
    #[must_use]
    pub fn new(name: &str, shell: &str) -> Desk {
        let folder = format!("mars-core-terminal-{}-{name}", process::id());
        let desk = Desk {
            folder: scratch().join(folder),
        };
        remove_dir_if_present(&desk.folder);
        desk.log_in_with(shell);
        desk.write("own-ghostty", MARS_GHOSTTY);
        for (file, default, other) in [
            ("prompts.json", "robbyrussell", "agnoster"),
            ("fish.json", "default", "ys"),
            ("bash.json", "bash", "arrow"),
        ] {
            let list = json!({"default": default, "columns": 68, "prompts": [
                {"id": default, "lines": []},
                {"id": other, "lines": [[["alice", 1]]]},
            ]});
            let path = desk
                .folder
                .join("prefix/share/mars/theme/prompts")
                .join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, list.to_string()).unwrap();
        }
        desk
    }

    pub fn log_in_with(&self, shell: &str) {
        let uid = rustix::process::getuid().as_raw();
        let passwd = self.folder.join("root/etc/passwd");
        fs::create_dir_all(passwd.parent().unwrap()).unwrap();
        fs::write(
            passwd,
            format!("alice:x:{uid}:{uid}::/home/alice:{shell}\n"),
        )
        .unwrap();
    }

    #[must_use]
    pub fn start(&self, ghostty: Ghostty) -> Core {
        let bin = self.folder.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = match ghostty {
            Ghostty::Missing => bin.display().to_string(),
            Ghostty::Answers | Ghostty::AnswersOnceTold | Ghostty::Fails => {
                let body = match ghostty {
                    Ghostty::Fails => "exit 1\n".to_string(),
                    Ghostty::AnswersOnceTold => format!("{WAITS_FOR_LEAVE}{STAND_IN}"),
                    _ => STAND_IN.to_string(),
                };
                logging_script(&bin, "ghostty", &body);
                format!("{}:{}", bin.display(), env::var("PATH").unwrap())
            }
        };
        let home = self.folder.join("home");
        let prefix = self.folder.join("prefix");
        let root = self.folder.join("root");
        Core::start_with(
            &["--modules", "terminal"],
            &[
                ("HOME", home.to_str().unwrap()),
                ("MARS_PREFIX", prefix.to_str().unwrap()),
                ("MARS_SYSROOT", root.to_str().unwrap()),
                ("PATH", &path),
                ("SHELL", "/usr/bin/bash"),
                ("ZDOTDIR", ""),
            ],
        )
    }

    #[must_use]
    pub fn path(&self, file: &str) -> PathBuf {
        if ["own-ghostty", "may-answer"].contains(&file) || file.starts_with('.') {
            self.folder.join("home").join(file)
        } else {
            self.folder.join(file)
        }
    }

    pub fn write(&self, file: &str, text: &str) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[must_use]
    pub fn read(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.path(file)).ok()
    }

    #[must_use]
    pub fn zsh_line(&self) -> String {
        let setup = self.path("prefix/share/mars/zsh/zshrc");
        format!("source {}", setup.display())
    }

    #[must_use]
    pub fn asked_ghostty(&self) -> usize {
        calls(&self.folder.join("bin")).len()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        remove_dir_if_present(&self.folder);
    }
}

pub fn ask(core: &Core, verb: &str, args: Value) -> Result<Value, CallError> {
    core.client(Role::Ctl).call(verb, args).unwrap()
}

#[track_caller]
pub fn done(core: &Core, verb: &str, args: Value) {
    ask(core, verb, args).unwrap();
}

#[track_caller]
pub fn shows(core: &Core, topic: &str, key: &str, value: &Value) {
    let mut client = core.client(Role::Ctl);
    client.sub(&[topic]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    until(&mut client, LONG_WAIT, |msg| {
        mirror.apply(msg).expect("each message follows the last");
        mirror.get(topic).is_some_and(|shown| shown[key] == *value)
    });
}
