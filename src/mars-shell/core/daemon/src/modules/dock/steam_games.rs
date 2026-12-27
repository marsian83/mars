use std::collections::HashMap;

use super::desk::DeskWindow;
use crate::util::desktop::AppIndex;
use crate::util::steam::game::{self, Game};
use crate::util::steam::installed;

#[derive(Debug, Default)]
pub(crate) struct SteamGames {
    looked_up_by_class: HashMap<String, Option<Game>>,
}

impl SteamGames {
    #[must_use]
    pub(super) fn of_class(&self, class: &str) -> Option<&Game> {
        self.looked_up_by_class.get(class)?.as_ref()
    }

    pub(crate) async fn look_up_new(&mut self, windows: &[DeskWindow], apps: &AppIndex) {
        self.forget_incomplete_without_a_window(windows);
        for class in self.unknown_classes(windows, apps) {
            let looked_up = class.clone();
            let found = tokio::task::spawn_blocking(move || {
                game::installed_game(&installed::root(), game::app_id_of_class(&looked_up)?)
            })
            .await;
            match found {
                Ok(game) => {
                    self.looked_up_by_class.insert(class, game);
                }
                Err(error) => log::warn!("dock: Steam's library: {error}"),
            }
        }
    }

    fn forget_incomplete_without_a_window(&mut self, windows: &[DeskWindow]) {
        self.looked_up_by_class.retain(|class, game| {
            game.as_ref().is_some_and(|game| game.icon.is_some())
                || windows.iter().any(|window| window.class == *class)
        });
    }

    fn unknown_classes(&self, windows: &[DeskWindow], apps: &AppIndex) -> Vec<String> {
        let mut classes: Vec<String> = windows
            .iter()
            .map(|window| &window.class)
            .filter(|class| game::app_id_of_class(class).is_some())
            .filter(|class| !self.looked_up_by_class.contains_key(*class))
            .filter(|class| apps.entry_for(class).is_none())
            .cloned()
            .collect();
        classes.sort();
        classes.dedup();
        classes
    }

    #[cfg(test)]
    pub(super) fn knowing(class: &str, game: Game) -> SteamGames {
        SteamGames {
            looked_up_by_class: HashMap::from([(class.to_string(), Some(game))]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(icon: Option<&str>) -> Game {
        Game {
            name: "Portal".into(),
            icon: icon.map(String::from),
        }
    }

    #[test]
    fn only_a_whole_answer_outlives_its_window() {
        let mut games = SteamGames {
            looked_up_by_class: HashMap::from([
                ("steam_app_1".into(), Some(named(Some("/steam/1.jpg")))),
                ("steam_app_2".into(), Some(named(None))),
                ("steam_app_3".into(), None),
            ]),
        };
        games.forget_incomplete_without_a_window(&[]);
        let kept: Vec<&String> = games.looked_up_by_class.keys().collect();
        assert_eq!(kept, ["steam_app_1"]);
    }
}
