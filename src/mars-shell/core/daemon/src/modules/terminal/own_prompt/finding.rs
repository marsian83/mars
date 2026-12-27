use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::shell::Shell;
use super::shell_line;
use crate::util::xdg;

const BASH_STOCK_PROMPTS: [&str; 2] = [r"[\u@\h \W]\$ ", r"\s-\v\$ "];
const BEFORE_AN_ASSIGNMENT: [&str; 9] = [
    "{", "!", "if", "elif", "then", "else", "do", "while", "until",
];
const DECLARATIONS: [&str; 5] = ["export", "declare", "typeset", "local", "readonly"];
const PROMPT_TOOLS: [&str; 3] = ["powerlevel10k", "p10k", "liquidprompt"];
const TOOLS_STARTED_PER_SHELL: [&str; 2] = ["starship", "oh-my-posh"];
const OH_MY_ZSH: &str = "oh-my-zsh.sh";
const FISH_PROMPT_FILE: &str = "functions/fish_prompt.fish";
const FISH_CONFIG_FILE: &str = "config.fish";
const FISH_CONF_FOLDER: &str = "conf.d";
const FISH_EXTENSION: &str = "fish";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SetBy {
    PromptCommand,
    Prompt,
}

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) struct OwnPrompt {
    file: String,
    by: SetBy,
}

impl OwnPrompt {
    pub(in super::super) fn published(&self) -> Value {
        let by = match self.by {
            SetBy::PromptCommand => "prompt_command",
            SetBy::Prompt => "prompt",
        };
        json!({"file": self.file, "by": by})
    }
}

pub(in super::super) fn found(shell: &Shell) -> Option<OwnPrompt> {
    match shell {
        Shell::Bash => in_file(&xdg::home().join(".bashrc"), shell),
        Shell::Zsh => in_file(&xdg::home().join(".zshrc"), shell),
        Shell::Fish => in_fish_folder(&xdg::config().join("fish")),
        Shell::Other(_) => None,
    }
}

fn in_fish_folder(folder: &Path) -> Option<OwnPrompt> {
    let own_function = folder.join(FISH_PROMPT_FILE);
    if own_function.exists() {
        return Some(OwnPrompt {
            file: name_of(&own_function),
            by: SetBy::Prompt,
        });
    }
    let mut files = vec![folder.join(FISH_CONFIG_FILE)];
    files.extend(fish_files_in(&folder.join(FISH_CONF_FOLDER)));
    files.iter().find_map(|file| in_file(file, &Shell::Fish))
}

fn fish_files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|found| found == FISH_EXTENSION)
        })
        .collect();
    files.sort();
    files
}

fn in_file(file: &Path, shell: &Shell) -> Option<OwnPrompt> {
    let text = fs::read(file).ok()?;
    let by = set_in(&String::from_utf8_lossy(&text), shell)?;
    Some(OwnPrompt {
        file: name_of(file),
        by,
    })
}

fn name_of(file: &Path) -> String {
    file.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn set_in(text: &str, shell: &Shell) -> Option<SetBy> {
    let lines: Vec<&str> = text.lines().collect();
    let themes_loaded_at = lines
        .iter()
        .rposition(|line| shell_line::parsed(line).code.contains(OH_MY_ZSH));
    lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| {
            let theme_loads = themes_loaded_at.is_some_and(|loaded_at| at < loaded_at);
            set_by(line, shell, theme_loads)
        })
        .max()
}

fn set_by(line: &str, shell: &Shell, theme_loads: bool) -> Option<SetBy> {
    let parsed = shell_line::parsed(line);
    if starts_a_prompt_tool(parsed.code, shell) {
        return Some(SetBy::Prompt);
    }
    parsed
        .commands
        .iter()
        .filter_map(|words| match shell {
            Shell::Fish => defines_fish_prompt(words).then_some(SetBy::Prompt),
            _ => assigned(words)
                .filter_map(|word| assignment_sets(word, shell, theme_loads))
                .max(),
        })
        .max()
}

fn starts_a_prompt_tool(code: &str, shell: &Shell) -> bool {
    PROMPT_TOOLS.iter().any(|tool| code.contains(tool))
        || TOOLS_STARTED_PER_SHELL
            .iter()
            .any(|tool| code.contains(&format!("{tool} init {}", shell.name())))
}

fn defines_fish_prompt(words: &[String]) -> bool {
    matches!(words, [keyword, name, ..] if keyword == "function" && name == "fish_prompt")
}

fn assigned(words: &[String]) -> impl Iterator<Item = &str> {
    let mut words = words
        .iter()
        .map(String::as_str)
        .skip_while(|word| BEFORE_AN_ASSIGNMENT.contains(word))
        .peekable();
    let declares = words.next_if(|word| DECLARATIONS.contains(word)).is_some();
    words.take_while(move |word| declares || word.contains('='))
}

fn assignment_sets(word: &str, shell: &Shell, theme_loads: bool) -> Option<SetBy> {
    let (target, value) = word.split_once('=')?;
    let (name, appends) = target
        .strip_suffix('+')
        .map_or((target, false), |name| (name, true));
    match (shell, name) {
        (Shell::Bash, "PS1") => (!BASH_STOCK_PROMPTS.contains(&value)).then_some(SetBy::Prompt),
        (Shell::Bash, "PROMPT_COMMAND") => {
            let keeps = value.contains("$PROMPT_COMMAND") || value.contains("${PROMPT_COMMAND");
            (!appends && !keeps).then_some(SetBy::PromptCommand)
        }
        (Shell::Zsh, "ZSH_THEME") => theme_loads.then_some(SetBy::Prompt),
        (Shell::Zsh, "PROMPT" | "PS1") => Some(SetBy::Prompt),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOCK_BASHRC: &str = "#\n# ~/.bashrc\n#\n\n# If not running interactively, don't do anything\n\
        [[ $- != *i* ]] && return\n\nalias ls='ls --color=auto'\nalias grep='grep --color=auto'\n\
        PS1='[\\u@\\h \\W]\\$ '\n";
    const MARS_ZSHRC: &str = include_str!("../../../../../../../../zsh/user-zshrc");

    #[test]
    fn stock_and_marss_own_files_set_no_prompt() {
        assert_eq!(set_in(STOCK_BASHRC, &Shell::Bash), None);
        assert_eq!(set_in(MARS_ZSHRC, &Shell::Zsh), None);
    }

    #[test]
    fn bash_lines_that_set_a_prompt_or_replace_the_command() {
        for (line, expected) in [
            (r"PS1='\w> '", Some(SetBy::Prompt)),
            (r#"export PS1="\u \$ ""#, Some(SetBy::Prompt)),
            (r"  [ -t 1 ] && PS1='> '", Some(SetBy::Prompt)),
            (r#"PS1="[\u@\h \W]\\$ ""#, None),
            (r"PS1='\s-\v\$ '", None),
            (r"# PS1='> '", None),
            ("PROMPT_COMMAND=mine", Some(SetBy::PromptCommand)),
            ("PROMPT_COMMAND=(mine)", Some(SetBy::PromptCommand)),
            ("PROMPT_COMMAND+=mine", None),
            ("PROMPT_COMMAND+=(mine)", None),
            (r#"PROMPT_COMMAND="$PROMPT_COMMAND; x""#, None),
            (
                r#"PROMPT_COMMAND="x${PROMPT_COMMAND:+;$PROMPT_COMMAND}""#,
                None,
            ),
            (r#"eval "$(starship init bash)""#, Some(SetBy::Prompt)),
            (r#"# eval "$(starship init bash)""#, None),
            (
                "source /usr/share/liquidprompt/liquidprompt",
                Some(SetBy::Prompt),
            ),
            ("echo PS1=x", None),
        ] {
            assert_eq!(set_by(line, &Shell::Bash, true), expected, "{line}");
        }
    }

    #[test]
    fn a_prompt_wins_over_a_replaced_command() {
        let text = "PS1='> '\nPROMPT_COMMAND=mine\n";
        assert_eq!(set_in(text, &Shell::Bash), Some(SetBy::Prompt));
    }

    #[test]
    fn a_zsh_theme_counts_only_above_the_line_that_loads_it() {
        let loads = "source $ZSH/oh-my-zsh.sh\n";
        let names = "ZSH_THEME=agnoster\n";
        let set = |text: &str| set_in(text, &Shell::Zsh);
        assert_eq!(set(&format!("{names}{loads}")), Some(SetBy::Prompt));
        assert_eq!(set(&format!("{loads}{names}")), None);
        assert_eq!(set(&format!("{MARS_ZSHRC}{names}")), None);
    }

    #[test]
    fn zsh_and_fish_lines() {
        for (shell, line, expected) in [
            (Shell::Zsh, "ZSH_THEME=agnoster", Some(SetBy::Prompt)),
            (Shell::Zsh, "PROMPT='%~ '", Some(SetBy::Prompt)),
            (Shell::Zsh, "# ZSH_THEME=agnoster", None),
            (
                Shell::Zsh,
                "[[ ! -f ~/.p10k.zsh ]] || source ~/.p10k.zsh",
                Some(SetBy::Prompt),
            ),
            (Shell::Zsh, "PROMPT_COMMAND=x", None),
            (Shell::Fish, "function fish_prompt", Some(SetBy::Prompt)),
            (Shell::Fish, "# function fish_prompt", None),
            (Shell::Fish, "function fish_greeting", None),
            (
                Shell::Fish,
                "oh-my-posh init fish | source",
                Some(SetBy::Prompt),
            ),
        ] {
            assert_eq!(set_by(line, &shell, true), expected, "{line}");
        }
    }
}
