use std::io;

use crate::modules::theme::ghostty_file::ghostty_file_follows;
use crate::modules::theme::rendering::theme_dir;
use crate::modules::theme::settings_file::TerminalSetting;
use crate::util::atomic_file::placed;

const FILE_NAME: &str = "bash";
pub(super) const GHOSTTY_FILE_NAME: &str = "ghostty-bash";
const GHOSTTY_CONFIG: &str = "bash/ghostty-prompt.conf";
const BASH_OWN_PROMPT: &str = "bash";

fn picked(setting: &TerminalSetting) -> Option<&str> {
    setting
        .prompt_bash
        .as_deref()
        .filter(|id| *id != BASH_OWN_PROMPT)
}

pub(super) fn follows(setting: &TerminalSetting) -> io::Result<()> {
    let picked = picked(setting);
    let text = picked.map(|id| format!("{id}\n"));
    placed(&theme_dir().join(FILE_NAME), text.as_deref())?;
    let config = mars_prefix::share().join(GHOSTTY_CONFIG);
    let loads = picked.map(|_| format!("config-file = {}\n", config.display()));
    ghostty_file_follows(&theme_dir().join(GHOSTTY_FILE_NAME), loads.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bashs_own_prompt_counts_as_none_picked() {
        let with = |id: &str| TerminalSetting {
            prompt_bash: Some(id.into()),
            ..TerminalSetting::default()
        };
        assert_eq!(picked(&with("arrow")), Some("arrow"));
        assert_eq!(picked(&with("bash")), None);
        assert_eq!(picked(&TerminalSetting::default()), None);
    }
}
