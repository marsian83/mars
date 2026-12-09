use std::collections::HashSet;
use std::io;
use std::path::Path;

use serde::Serialize;
use tokio::fs;

use crate::util::xdg;

const ALIASES: &str = ".oh-my-zsh/custom";
const ALIASES_EXTENSION: &str = "zsh";
const TAG: &str = "learn:";
const INDENT: &str = "  ";
const COLUMN_GAP: &str = "  ";

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct Group {
    name: String,
    commands: Vec<Command>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct Command {
    name: String,
    summary: String,
    runs: String,
    usages: Vec<Usage>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct Usage {
    usage: String,
    description: String,
}

struct Tag<'a> {
    group: &'a str,
    summary: &'a str,
}

impl<'a> Tag<'a> {
    fn of(text: &'a str) -> Option<Tag<'a>> {
        let (group, summary) = text.trim().strip_prefix(TAG)?.split_once(':')?;
        Some(Tag {
            group: group.trim(),
            summary: summary.trim(),
        })
    }
}

struct Alias<'a> {
    name: &'a str,
    runs: &'a str,
    tag: Option<Tag<'a>>,
}

impl<'a> Alias<'a> {
    fn of(line: &'a str) -> Option<Alias<'a>> {
        let (name, value) = line.trim().strip_prefix("alias ")?.split_once('=')?;
        let (runs, after) = match value.chars().next() {
            Some(quote @ ('\'' | '"')) => value[1..].split_once(quote)?,
            _ => value.split_once(char::is_whitespace).unwrap_or((value, "")),
        };
        let tag = after.trim().strip_prefix('#').and_then(Tag::of);
        Some(Alias {
            name: name.trim(),
            runs,
            tag,
        })
    }

    fn program(&self) -> &'a str {
        self.runs.split_whitespace().next().unwrap_or_default()
    }
}

struct TextFile {
    name: String,
    text: String,
}

struct Block<'a> {
    tag: Tag<'a>,
    lines: Vec<&'a str>,
}

impl<'a> Block<'a> {
    fn of(text: &'a str) -> Option<Block<'a>> {
        let mut lines = text
            .lines()
            .map(|line| line.strip_prefix('#').unwrap_or(line));
        let tag = lines.by_ref().find_map(Tag::of)?;
        let lines = lines
            .take_while(|line| line.starts_with(INDENT) && !line.trim().is_empty())
            .collect();
        Some(Block { tag, lines })
    }

    fn usages(&self, names: &[&str]) -> Vec<Usage> {
        let mut usages: Vec<Usage> = Vec::new();
        for line in &self.lines {
            let text = line.trim();
            if let Some(last) = usages.last_mut()
                && !names.iter().any(|name| starts_with_word(text, name))
            {
                last.description = format!("{} {text}", last.description).trim().to_string();
                continue;
            }
            let (usage, description) = text.split_once(COLUMN_GAP).unwrap_or((text, ""));
            usages.push(Usage {
                usage: usage.trim_end().to_string(),
                description: description.trim().to_string(),
            });
        }
        usages
    }
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

pub(super) async fn read() -> io::Result<Vec<Group>> {
    let alias_folder = xdg::home().join(ALIASES);
    let script_folder = mars_prefix::scripts();
    let (alias_files, scripts) = tokio::join!(
        texts_in(&alias_folder, Some(ALIASES_EXTENSION)),
        texts_in(&script_folder, None)
    );
    let aliases: String = alias_files?
        .into_iter()
        .map(|file| file.text)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(listed(&aliases, &scripts?))
}

async fn texts_in(folder: &Path, extension: Option<&str>) -> io::Result<Vec<TextFile>> {
    let mut entries = match fs::read_dir(folder).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let wanted =
            extension.is_none_or(|wanted| path.extension().is_some_and(|found| found == wanted));
        if !wanted || !fs::metadata(&path).await.is_ok_and(|meta| meta.is_file()) {
            continue;
        }
        let Ok(text) = String::from_utf8(fs::read(&path).await?) else {
            continue;
        };
        files.push(TextFile {
            name: entry.file_name().to_string_lossy().into_owned(),
            text,
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

fn listed(aliases: &str, scripts: &[TextFile]) -> Vec<Group> {
    let aliases: Vec<Alias> = aliases.lines().filter_map(Alias::of).collect();
    let blocks: Vec<(&TextFile, Block)> = scripts
        .iter()
        .filter_map(|script| Some((script, Block::of(&script.text)?)))
        .collect();
    let mut covered: HashSet<&str> = HashSet::new();
    let mut found: Vec<(&str, Command)> = Vec::new();
    for alias in &aliases {
        let script = blocks
            .iter()
            .find(|(script, _)| script.name == alias.program());
        if let Some((script, block)) = script {
            covered.insert(&script.name);
            let mut names = vec![script.name.as_str()];
            names.extend(
                aliases
                    .iter()
                    .filter(|a| a.program() == script.name)
                    .map(|a| a.name),
            );
            found.push((
                block.tag.group,
                command(
                    alias.name,
                    script.name.clone(),
                    &block.tag,
                    block.usages(&names),
                ),
            ));
        } else if let Some(tag) = &alias.tag {
            found.push((
                tag.group,
                command(alias.name, alias.runs.to_string(), tag, vec![]),
            ));
        }
    }
    for (script, block) in &blocks {
        if !covered.contains(script.name.as_str()) {
            let usages = block.usages(&[&script.name]);
            found.push((
                block.tag.group,
                command(&script.name, String::new(), &block.tag, usages),
            ));
        }
    }
    gathered(found)
}

fn command(name: &str, runs: String, tag: &Tag, usages: Vec<Usage>) -> Command {
    Command {
        name: name.to_string(),
        summary: tag.summary.to_string(),
        runs,
        usages,
    }
}

fn gathered(found: Vec<(&str, Command)>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (group, command) in found {
        match groups.iter_mut().find(|g| g.name == group) {
            Some(existing) => existing.commands.push(command),
            None => groups.push(Group {
                name: group.to_string(),
                commands: vec![command],
            }),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str, text: &str) -> TextFile {
        TextFile {
            name: name.into(),
            text: text.into(),
        }
    }

    fn usage(usage: &str, description: &str) -> Usage {
        Usage {
            usage: usage.into(),
            description: description.into(),
        }
    }

    #[test]
    fn a_tagged_script_lists_its_usage_lines_until_the_block_ends() {
        let power = script(
            "mars-power",
            "#!/bin/sh\n# Battery and power.\n# learn: Power: Modes and the charge limit\n\
             #   mars-power mode NAME   low-power | quiet\n\
             #                          | balanced\n\
             #   mars-power full-once   charge to 100% once\n\
             # Also, for scripts:\n\
             #   mars-power raw   not listed\n",
        );
        let groups = listed("", &[power]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "Power");
        let command = &groups[0].commands[0];
        assert_eq!(command.name, "mars-power");
        assert_eq!(command.summary, "Modes and the charge limit");
        assert_eq!(
            command.usages,
            vec![
                usage("mars-power mode NAME", "low-power | quiet | balanced"),
                usage("mars-power full-once", "charge to 100% once"),
            ]
        );
    }

    #[test]
    fn a_docstring_block_reads_as_a_comment_block_does() {
        let log = script(
            "mars-sleep-log",
            "#!/usr/bin/env python3\n\"\"\"What each sleep cost.\n\n\
             learn: Power: What each sleep cost\n  mars-sleep-log     the last 15\n  mars-sleep-log N   the last N\n\n\"\"\"\n",
        );
        let usages = &listed("", &[log])[0].commands[0].usages;
        assert_eq!(
            *usages,
            vec![
                usage("mars-sleep-log", "the last 15"),
                usage("mars-sleep-log N", "the last N")
            ]
        );
    }

    #[test]
    fn an_alias_of_a_tagged_script_takes_its_place_under_the_alias_name() {
        let update = script(
            "mars-update",
            "# learn: Everyday: Update everything\n#   update   pull, upgrade, set up\n",
        );
        let groups = listed("alias update=mars-update\n", &[update]);
        let commands = &groups[0].commands;
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].name, "update");
        assert_eq!(commands[0].runs, "mars-update");
        assert_eq!(
            commands[0].usages,
            vec![usage("update", "pull, upgrade, set up")]
        );
    }

    #[test]
    fn a_tagged_alias_is_listed_with_what_it_runs() {
        let aliases = "alias ls='eza -lh --icons=auto'  # learn: Everyday: List files\n\
                       alias open='xdg-open'\n";
        let groups = listed(aliases, &[]);
        assert_eq!(
            groups,
            vec![Group {
                name: "Everyday".into(),
                commands: vec![Command {
                    name: "ls".into(),
                    summary: "List files".into(),
                    runs: "eza -lh --icons=auto".into(),
                    usages: vec![],
                }],
            }]
        );
    }

    #[test]
    fn groups_keep_the_order_they_first_appear_in() {
        let aliases = "alias cat='bat'  # learn: Everyday: Show a file\n";
        let scripts = [
            script("mars-game", "# learn: Games: Start a game\n"),
            script("mars-restart-app", "# learn: Everyday: Restart an app\n"),
            script("mars-osd", "# The volume pop-up\n"),
        ];
        let groups = listed(aliases, &scripts);
        let names: Vec<(&str, usize)> = groups
            .iter()
            .map(|g| (g.name.as_str(), g.commands.len()))
            .collect();
        assert_eq!(names, vec![("Everyday", 2), ("Games", 1)]);
    }
}
