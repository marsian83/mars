use std::ops::Range;

use super::key_values;
use super::key_values::Block;
use super::key_values::Edit;
use super::key_values::Value;
use super::key_values::tabs;

const STEAM_PATH: [&str; 4] = ["InstallConfigStore", "Software", "Valve", "Steam"];
const MAPPING: &str = "CompatToolMapping";
const EVERY_OTHER_GAME: &str = "0";
const TOOL_NAME: &str = "name";
const PRIORITY_OF_EVERY_OTHER_GAME: &str = "75";
const PRIORITY_OF_ONE_GAME: &str = "250";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum For<'game> {
    EveryOtherGame,
    Game(&'game str),
}

impl For<'_> {
    fn key(&self) -> &str {
        match self {
            For::EveryOtherGame => EVERY_OTHER_GAME,
            For::Game(app_id) => app_id,
        }
    }

    fn entry(&self, depth: usize, tool: &str) -> String {
        let outer = tabs(depth);
        let inner = tabs(depth + 1);
        let key = self.key();
        let priority = match self {
            For::EveryOtherGame => PRIORITY_OF_EVERY_OTHER_GAME,
            For::Game(_) => PRIORITY_OF_ONE_GAME,
        };
        format!(
            "{outer}\"{key}\"\n{outer}{{\n{inner}\"{TOOL_NAME}\"\t\t\"{tool}\"\n{inner}\"config\"\t\t\"\"\n{inner}\"priority\"\t\t\"{priority}\"\n{outer}}}\n"
        )
    }
}

pub(super) struct SteamPlay {
    text: String,
    steam: Block,
}

struct Choice {
    game: Range<usize>,
    whole: Range<usize>,
    depth: usize,
    tool: Option<Range<usize>>,
}

impl SteamPlay {
    #[must_use]
    pub(super) fn parse(text: String) -> Option<SteamPlay> {
        let steam = key_values::parse(&text)?.into_path(&text, &STEAM_PATH)?;
        Some(SteamPlay { text, steam })
    }

    #[must_use]
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    fn mapping(&self) -> Option<&Block> {
        self.steam.blocks_named(&self.text, MAPPING).next()
    }

    fn choices(&self) -> Vec<Choice> {
        let Some(mapping) = self.mapping() else {
            return Vec::new();
        };
        mapping
            .pairs
            .iter()
            .filter_map(|pair| {
                let Value::Block(game) = &pair.value else {
                    return None;
                };
                let tool = game.texts_named(&self.text, TOOL_NAME).next();
                let after_close = game.close + 1;
                let end = if self.text[after_close..].starts_with('\n') {
                    after_close + 1
                } else {
                    after_close
                };
                Some(Choice {
                    game: pair.key.clone(),
                    whole: key_values::line_start(&self.text, pair.key.start - 1)..end,
                    depth: mapping.depth,
                    tool,
                })
            })
            .collect()
    }

    #[must_use]
    pub(super) fn tool_for(&self, whom: For<'_>) -> Option<&str> {
        self.choices_for(whom)
            .find_map(|choice| Some(&self.text[choice.tool?]))
            .filter(|tool| !tool.is_empty())
    }

    fn choices_for(&self, whom: For<'_>) -> impl Iterator<Item = Choice> {
        self.choices()
            .into_iter()
            .filter(move |choice| self.text[choice.game.clone()] == *whom.key())
    }

    #[must_use]
    pub(super) fn with(&self, whom: For<'_>, tool: Option<&str>) -> String {
        let mut edits: Vec<Edit> = self
            .choices_for(whom)
            .map(|choice| match (tool, choice.tool) {
                (Some(tool), Some(named)) => Edit {
                    replaced: named,
                    with: tool.to_string(),
                },
                (Some(tool), None) => Edit {
                    replaced: choice.whole,
                    with: whom.entry(choice.depth, tool),
                },
                (None, _) => Edit {
                    replaced: choice.whole,
                    with: String::new(),
                },
            })
            .collect();
        if let (true, Some(tool)) = (edits.is_empty(), tool) {
            edits.push(self.added(whom, tool));
        }
        key_values::edited(&self.text, edits)
    }

    fn added(&self, whom: For<'_>, tool: &str) -> Edit {
        let (at, with) = if let Some(mapping) = self.mapping() {
            (
                mapping.line_start_of_close(&self.text),
                whom.entry(mapping.depth, tool),
            )
        } else {
            let outer = tabs(self.steam.depth);
            let entry = whom.entry(self.steam.depth + 1, tool);
            (
                self.steam.line_start_of_close(&self.text),
                format!("{outer}\"{MAPPING}\"\n{outer}{{\n{entry}{outer}}}\n"),
            )
        };
        Edit {
            replaced: at..at,
            with,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GE: &str = "Proton-GE";
    const CONFIG: &str = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t\t\"728880\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"proton_hotfix\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"250\"\n\t\t\t\t\t}\n\t\t\t\t\t\"381210\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"GE-Proton10-29\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"250\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t\"AutoUpdateWindowEnabled\"\t\t\"0\"\n\t\t\t}\n\t\t}\n\t}\n}\n";

    fn config(text: &str) -> SteamPlay {
        SteamPlay::parse(text.to_string()).unwrap()
    }

    #[test]
    fn a_default_is_added_beside_the_choices_of_single_games() {
        let before = config(CONFIG);
        assert_eq!(before.tool_for(For::EveryOtherGame), None);
        assert_eq!(before.tool_for(For::Game("728880")), Some("proton_hotfix"));
        let on = before.with(For::EveryOtherGame, Some(GE));
        let expected = CONFIG.replace(
            "\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t\"AutoUpdate",
            "\t\t\t\t\t}\n\t\t\t\t\t\"0\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"Proton-GE\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"75\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t\"AutoUpdate",
        );
        assert_eq!(on, expected);
        assert_eq!(config(&on).tool_for(For::EveryOtherGame), Some(GE));
        assert_eq!(config(&on).with(For::EveryOtherGame, Some(GE)), on);
        assert_eq!(config(&on).with(For::EveryOtherGame, None), CONFIG);
    }

    #[test]
    fn one_game_is_moved_added_or_taken_out_and_the_rest_is_kept() {
        let before = config(CONFIG);
        assert_eq!(
            before.with(For::Game("728880"), Some(GE)),
            CONFIG.replace("proton_hotfix", GE)
        );
        let added = before.with(For::Game("70"), Some("proton_9"));
        assert_eq!(config(&added).tool_for(For::Game("70")), Some("proton_9"));
        assert!(added.contains("\"70\"\n") && added.matches("\"250\"").count() == 3);
        assert_eq!(config(&added).with(For::Game("70"), None), CONFIG);
        assert_eq!(before.with(For::Game("70"), None), CONFIG);
    }

    #[test]
    fn changing_one_inline_mapping_preserves_its_neighbours() {
        let compact = CONFIG.split_whitespace().collect::<Vec<_>>().join(" ");
        let cleared = config(&compact).with(For::Game("728880"), None);
        let after = config(&cleared);
        assert!(after.tool_for(For::Game("728880")).is_none());
        assert_eq!(after.tool_for(For::Game("381210")), Some("GE-Proton10-29"));
        assert!(cleared.contains(r#""AutoUpdateWindowEnabled" "0""#));
        let added = after.with(For::EveryOtherGame, Some(GE));
        assert_eq!(config(&added).tool_for(For::EveryOtherGame), Some(GE));
        assert_eq!(
            config(&added).tool_for(For::Game("381210")),
            Some("GE-Proton10-29")
        );
    }

    #[test]
    fn a_game_without_a_tools_name_has_no_choice_and_can_get_one() {
        for nameless in [
            CONFIG.replace("proton_hotfix", ""),
            CONFIG.replace("\t\t\t\t\t\t\"name\"\t\t\"proton_hotfix\"\n", ""),
        ] {
            let before = config(&nameless);
            assert_eq!(before.tool_for(For::Game("728880")), None);
            let chosen = before.with(For::Game("728880"), Some(GE));
            assert_eq!(chosen, CONFIG.replace("proton_hotfix", GE));
        }
    }

    #[test]
    fn a_steam_block_without_a_mapping_gets_one() {
        let text = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n";
        let on = config(text).with(For::EveryOtherGame, Some(GE));
        assert_eq!(config(&on).tool_for(For::EveryOtherGame), Some(GE));
        assert!(on.contains("\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t\t\"0\"\n"));
        assert_eq!(config(text).with(For::EveryOtherGame, None), text);
    }

    #[test]
    fn a_file_without_steams_own_block_is_not_read() {
        for other in ["", "\"InstallConfigStore\"\n{\n}\n"] {
            assert!(SteamPlay::parse(other.to_string()).is_none(), "{other}");
        }
    }
}
