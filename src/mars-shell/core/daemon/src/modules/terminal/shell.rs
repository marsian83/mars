use std::ffi::OsStr;
use std::path::Path;

use crate::modules::theme::settings_file::{
    PROMPT, TERMINAL_PROMPT_BASH, TERMINAL_PROMPT_FISH, TerminalSetting,
};
use crate::util::accounts;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Shell {
    Zsh,
    Fish,
    Bash,
    Other(String),
}

impl Shell {
    pub(super) fn of_login() -> Shell {
        let uid = rustix::process::getuid().as_raw();
        Shell::at(
            &accounts::login_shell(uid)
                .or_else(accounts::users_shell)
                .unwrap_or_default(),
        )
    }

    fn at(path: &str) -> Shell {
        match Path::new(path)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
        {
            "zsh" => Shell::Zsh,
            "fish" => Shell::Fish,
            "bash" => Shell::Bash,
            other => Shell::Other(other.to_string()),
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::Bash => "bash",
            Shell::Other(name) => name,
        }
    }

    pub(super) fn list_file(&self) -> Option<&'static str> {
        match self {
            Shell::Zsh => Some("prompts.json"),
            Shell::Fish => Some("fish.json"),
            Shell::Bash => Some("bash.json"),
            Shell::Other(_) => None,
        }
    }

    pub(super) fn prompt_key(&self) -> Option<&'static str> {
        match self {
            Shell::Zsh => Some(PROMPT),
            Shell::Fish => Some(TERMINAL_PROMPT_FISH),
            Shell::Bash => Some(TERMINAL_PROMPT_BASH),
            Shell::Other(_) => None,
        }
    }

    pub(super) fn picked<'setting>(
        &self,
        setting: &'setting TerminalSetting,
    ) -> Option<&'setting str> {
        match self {
            Shell::Zsh => setting.prompt.as_deref(),
            Shell::Fish => setting.prompt_fish.as_deref(),
            Shell::Bash => setting.prompt_bash.as_deref(),
            Shell::Other(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_named_by_its_program() {
        assert_eq!(Shell::at("/usr/bin/zsh"), Shell::Zsh);
        assert_eq!(Shell::at("/bin/bash"), Shell::Bash);
        assert_eq!(Shell::at("/usr/bin/fish"), Shell::Fish);
        assert_eq!(Shell::at("/usr/bin/nu").name(), "nu");
        assert_eq!(Shell::at("").name(), "");
    }

    #[test]
    fn each_shell_has_its_own_pick() {
        let setting = TerminalSetting {
            prompt: Some("agnoster".into()),
            prompt_bash: Some("arrow".into()),
            ..TerminalSetting::default()
        };
        assert_eq!(Shell::Zsh.picked(&setting), Some("agnoster"));
        assert_eq!(Shell::Bash.picked(&setting), Some("arrow"));
        assert_eq!(Shell::Fish.picked(&setting), None);
    }
}
