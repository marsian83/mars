use super::steam_games::SteamGames;
use crate::util::desktop::{AppIndex, Entry};

const DESKTOP_SUFFIX: &str = ".desktop";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub id: String,
    pub name: String,
    pub icon: String,
}

impl Named {
    #[must_use]
    pub(super) fn of_entry(entry: &Entry) -> Named {
        Named {
            id: entry
                .id
                .strip_suffix(DESKTOP_SUFFIX)
                .unwrap_or(&entry.id)
                .to_string(),
            name: entry.name.clone(),
            icon: entry.icon.clone().unwrap_or_default(),
        }
    }

    #[must_use]
    pub(crate) fn of_class(class: &str, apps: &AppIndex, steam_games: &SteamGames) -> Named {
        apps.entry_for(class)
            .map(Named::of_entry)
            .or_else(|| Named::of_steam_game(class, steam_games))
            .unwrap_or_else(|| Named::unlisted(class))
    }

    fn of_steam_game(class: &str, steam_games: &SteamGames) -> Option<Named> {
        let game = steam_games.of_class(class)?;
        Some(Named {
            id: class.to_string(),
            name: game.name.clone(),
            icon: game.icon.clone().unwrap_or_default(),
        })
    }

    fn unlisted(class: &str) -> Named {
        Named {
            id: class.to_string(),
            name: class.to_string(),
            icon: String::new(),
        }
    }
}

#[must_use]
pub(super) fn desktop_file(app: &str) -> String {
    format!("{app}{DESKTOP_SUFFIX}")
}
