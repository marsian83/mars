use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::{shell_line, system_root};

pub const ZSHRC: &str = ".zshrc";
const ZSHENV: &str = ".zshenv";
const SYSTEM_ZSHENV: &str = "etc/zsh/zshenv";
const OWN_FOLDER_VARIABLE: &str = "ZDOTDIR";
const NAMES_OUR_SETUP: [&str; 2] = ["mars/zsh/zshrc", "MARS_TYPED_COMMAND_FILE"];
const LOAD_ONLY_THEIR_OWN: [&str; 6] = [
    "oh-my-zsh.sh",
    "nvm.sh",
    "p10k-instant-prompt",
    "powerlevel10k",
    "zsh-autosuggestions",
    "zsh-syntax-highlighting",
];
const ASSIGNS: [&str; 3] = ["export", "typeset", "local"];
const FILES_DEEP: u32 = 3;
const LARGEST_FILE: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loads {
    Yes,
    No,
    Unsure,
}

enum Target {
    File(PathBuf),
    Unknown,
}

#[must_use]
pub fn loads_our_setup(home: &Path) -> Loads {
    let told = env::var_os(OWN_FOLDER_VARIABLE).map(PathBuf::from);
    found(home, told.as_deref(), &system_root())
}

fn found(home: &Path, told: Option<&Path>, root: &Path) -> Loads {
    match through(&home.join(ZSHRC), home, FILES_DEEP) {
        Loads::No if zsh_may_read_another_folder(home, told, root) => Loads::Unsure,
        found => found,
    }
}

fn zsh_may_read_another_folder(home: &Path, told: Option<&Path>, root: &Path) -> bool {
    let told = told.is_some_and(|folder| !folder.as_os_str().is_empty() && folder != home);
    told || [home.join(ZSHENV), root.join(SYSTEM_ZSHENV)]
        .iter()
        .filter_map(|file| read(file))
        .any(|zshenv| code_has(&zshenv, OWN_FOLDER_VARIABLE))
}

fn through(file: &Path, home: &Path, deep: u32) -> Loads {
    let Some(text) = read(file) else {
        return Loads::Unsure;
    };
    if names_our_setup(&text) {
        return Loads::Yes;
    }
    let mut found = Loads::No;
    for target in loaded_by(&text, home) {
        let through_it = match target {
            Target::File(next) if !next.exists() => Loads::No,
            Target::File(next) if deep > 0 => through(&next, home, deep - 1),
            Target::File(_) | Target::Unknown => Loads::Unsure,
        };
        match through_it {
            Loads::Yes => return Loads::Yes,
            Loads::Unsure if file.starts_with(home) => found = Loads::Unsure,
            Loads::Unsure | Loads::No => {}
        }
    }
    found
}

fn read(file: &Path) -> Option<String> {
    let small = fs::metadata(file).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST_FILE);
    let bytes = small.then(|| fs::read(file).ok()).flatten()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn code_has(text: &str, words: &str) -> bool {
    text.lines()
        .any(|line| shell_line::parsed(line).code.contains(words))
}

fn names_our_setup(text: &str) -> bool {
    NAMES_OUR_SETUP.iter().any(|name| code_has(text, name))
}

fn loaded_by(text: &str, home: &Path) -> Vec<Target> {
    let folder = home.display().to_string();
    let mut variables = HashMap::from([
        ("HOME".to_string(), Some(folder.clone())),
        (OWN_FOLDER_VARIABLE.to_string(), Some(folder)),
    ]);
    let mut targets = Vec::new();
    for line in text.lines() {
        for command in shell_line::parsed(line).commands {
            let first = usize::from(ASSIGNS.contains(&command[0].as_str()));
            for word in &command[first..] {
                let Some((name, value)) = word.split_once('=').filter(|(name, _)| is_name(name))
                else {
                    break;
                };
                let value = expanded(value, &variables);
                variables
                    .entry(name.to_string())
                    .and_modify(|before| {
                        if *before != value {
                            *before = None;
                        }
                    })
                    .or_insert(value);
            }
            let loads = command
                .iter()
                .position(|word| word == "source" || word == ".");
            let Some(file) = loads.and_then(|at| command.get(at + 1)) else {
                continue;
            };
            if file.starts_with('<') || LOAD_ONLY_THEIR_OWN.iter().any(|own| file.contains(own)) {
                continue;
            }
            targets.push(expanded(file, &variables).map_or(Target::Unknown, |file| {
                Target::File(home.join(PathBuf::from(file)))
            }));
        }
    }
    targets
}

fn is_name(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn expanded(word: &str, variables: &HashMap<String, Option<String>>) -> Option<String> {
    let mut full = String::new();
    let mut rest = word;
    if let Some(under_home) = rest.strip_prefix('~') {
        if !under_home.is_empty() && !under_home.starts_with('/') {
            return None;
        }
        full.push_str(variables.get("HOME")?.as_deref()?);
        rest = under_home;
    }
    while let Some(at) = rest.find(['$', '`', '*', '?']) {
        full.push_str(&rest[..at]);
        rest = rest[at..].strip_prefix('$')?;
        let (name, fallback, after) = if let Some(braced) = rest.strip_prefix('{') {
            let (inside, after) = braced_to_its_end(braced)?;
            let (name, fallback) = inside
                .split_once(":-")
                .map_or((inside, None), |(name, fallback)| (name, Some(fallback)));
            (name, fallback, after)
        } else {
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            (&rest[..end], None, &rest[end..])
        };
        if !is_name(name) {
            return None;
        }
        match variables.get(name) {
            Some(value) => full.push_str(value.as_deref()?),
            None => full.push_str(&expanded(fallback?, variables)?),
        }
        rest = after;
    }
    full.push_str(rest);
    Some(full)
}

fn braced_to_its_end(braced: &str) -> Option<(&str, &str)> {
    let mut depth = 1_u32;
    for (at, c) in braced.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some((&braced[..at], &braced[at + 1..]));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    const REPO_ZSH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../zsh");

    struct Home(PathBuf);

    impl Home {
        fn with(name: &str, files: &[(&str, &str)]) -> Home {
            let home = env::temp_dir().join(format!("mars-zsh-setup-{}-{name}", process::id()));
            for (file, text) in files {
                let path = home.join(file);
                fs::create_dir_all(path.parent().expect("a file in home")).expect("a folder");
                fs::write(path, text).expect("a file");
            }
            Home(home)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn of_home(home: &Path) -> Loads {
        found(home, None, Path::new("/nonexistent"))
    }

    fn of_zshrc(name: &str, zshrc: &str) -> Loads {
        of_home(&Home::with(name, &[(ZSHRC, zshrc)]).0)
    }

    #[test]
    fn marss_own_files_load_it() {
        for file in ["user-zshrc", ".zshrc"] {
            let text = fs::read_to_string(Path::new(REPO_ZSH).join(file)).expect("Mars's file");
            assert_eq!(of_zshrc(file, &text), Loads::Yes, "{file}");
        }
    }

    #[test]
    fn a_file_of_ones_own_does_not() {
        let own = "export ZSH=\"$HOME/.oh-my-zsh\"\nZSH_THEME=robbyrussell\nplugins=(git)\n\
                   source $ZSH/oh-my-zsh.sh\nsource <(fzf --zsh)\n\
                   export NVM_DIR=\"$HOME/.nvm\"\n[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"\n\
                   source ${ZDOTDIR:-~}/.aliases\n";
        assert_eq!(of_zshrc("own", own), Loads::No);
        let instant_prompt = "if [[ -r \"${XDG_CACHE_HOME:-$HOME/.cache}/p10k-instant-prompt-${(%):-%n}.zsh\" ]]; then\n\
             source \"${XDG_CACHE_HOME:-$HOME/.cache}/p10k-instant-prompt-${(%):-%n}.zsh\"\nfi\n";
        assert_eq!(of_zshrc("instant", instant_prompt), Loads::No);
        assert_eq!(
            of_zshrc("comment", "# source /usr/share/mars/zsh/zshrc\n"),
            Loads::No
        );
    }

    #[test]
    fn what_a_loaded_file_loads_counts() {
        let home = Home::with(
            "through",
            &[
                (ZSHRC, "for_me=\"$HOME/dots\"\n. $for_me/first\n"),
                ("dots/first", "source ~/dots/second"),
                ("dots/second", "source /usr/share/mars/zsh/zshrc"),
            ],
        );
        assert_eq!(of_home(&home.0), Loads::Yes);
    }

    #[test]
    fn a_session_or_system_that_names_another_folder_is_unsure() {
        let home = Home::with(
            "named",
            &[(ZSHRC, "ls\n"), ("root/etc/zsh/zshenv", "ZDOTDIR=~/.zsh\n")],
        );
        let nowhere = Path::new("/nonexistent");
        assert_eq!(
            found(&home.0, Some(Path::new("/z")), nowhere),
            Loads::Unsure
        );
        assert_eq!(found(&home.0, Some(&home.0), nowhere), Loads::No);
        assert_eq!(found(&home.0, None, &home.0.join("root")), Loads::Unsure);
    }

    #[test]
    fn what_cannot_be_followed_is_unsure() {
        assert_eq!(
            of_zshrc("loop", "for f in ~/.zsh/*; do source $f; done\n"),
            Loads::Unsure
        );
        assert_eq!(
            of_zshrc("asks", "source $(brew --prefix)/x\n"),
            Loads::Unsure
        );
        let nested = Home::with(
            "nested",
            &[
                (ZSHRC, "source ~/dots/init.zsh\n"),
                ("dots/init.zsh", "for f in ~/dots/*.zsh; do . $f; done\n"),
            ],
        );
        assert_eq!(of_home(&nested.0), Loads::Unsure);
        let folder = env::temp_dir().join(format!("mars-zsh-package-{}", process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        let packaged = folder.join("plugin.zsh");
        fs::write(&packaged, "source ${0:A:h}/part.zsh\n").expect("a file");
        let zshrc = format!("source {}\n", packaged.display());
        assert_eq!(of_zshrc("packaged", &zshrc), Loads::No);
        fs::remove_dir_all(&folder).ok();
        let itself = Home::with("itself", &[(ZSHRC, "source ~/.zshrc\n")]);
        assert_eq!(of_home(&itself.0), Loads::Unsure);
        let elsewhere = Home::with(
            "elsewhere",
            &[(ZSHRC, "ls\n"), (ZSHENV, "export ZDOTDIR=~/.config/zsh\n")],
        );
        assert_eq!(of_home(&elsewhere.0), Loads::Unsure);
        assert_eq!(of_home(Path::new("/nonexistent")), Loads::Unsure);
        assert_eq!(
            of_zshrc("either", "d=~/a\n[[ -d /b ]] && d=/b\nsource $d/zshrc\n"),
            Loads::Unsure
        );
    }
}
