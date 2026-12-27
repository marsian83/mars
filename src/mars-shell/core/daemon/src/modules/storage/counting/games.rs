use std::path::Path;

use super::places::{Place, Programs};
use super::plan::SameDisk;
use super::rows::Row;
use crate::util::steam::app_info;
use crate::util::steam::installed::{self, Manifest};

pub(super) const SAVES: &str = "saves";
pub(super) const STEAM: &str = "steam";
const STEAM_PROGRAMS: Programs = &["steam"];
const GAME: &str = "game:";

#[must_use]
pub(super) fn item_of(app_id: &str) -> String {
    format!("{GAME}{app_id}")
}

pub(super) struct Library {
    pub(super) places: Vec<Place>,
    pub(super) games: Vec<Manifest>,
}

#[must_use]
pub(super) fn library(steam: &Path, disk: &SameDisk) -> Library {
    let info = app_info::of_every_app(steam);
    let mut folders = installed::library_folders(steam);
    folders.retain(|folder| disk.real_path(folder).is_some());
    let (games, tools): (Vec<Manifest>, Vec<Manifest>) = installed::manifests_in(&folders)
        .into_iter()
        .partition(|manifest| installed::is_launched(&manifest.name, info.get(&manifest.app_id)));
    let mut places = Vec::new();
    for game in &games {
        if let Some(folder) = &game.folder {
            let item = item_of(&game.app_id);
            places.push(Place::new(folder.clone(), Row::Games, Some(&item)));
        }
    }
    for tool in tools {
        if let Some(folder) = tool.folder {
            places.push(Place::new(folder, Row::Games, Some(STEAM)));
        }
    }
    folders.push(steam.to_path_buf());
    for folder in folders {
        let steamapps = folder.join("steamapps");
        let shaders = Place::new(steamapps.join("shadercache"), Row::Shaders, Some("Steam"));
        places.push(shaders.used_by(STEAM_PROGRAMS));
        places.push(Place::new(
            steamapps.join("compatdata"),
            Row::Games,
            Some(SAVES),
        ));
        places.push(Place::new(steamapps, Row::Games, Some(STEAM)));
    }
    places.push(Place::new(steam.to_path_buf(), Row::Games, Some(STEAM)));
    Library { places, games }
}
