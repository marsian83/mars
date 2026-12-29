use std::collections::{HashMap, HashSet};

use mars_pacman::{OwnPackages, shown_version};
use serde_json::{Value, json};

use super::super::themed_browser;
use super::super::web_app::is_web_app;
use super::packages::{Package, Packages};
use crate::util::desktop::{AppIndex, Entry};
use crate::util::steam::game;

const MARS_APP_ID_PREFIX: &str = "com.marslinux.";
const FLATPAK_LAUNCHERS: &str = "flatpak/exports/share";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    Asked,
    WithOthers,
    Hidden,
}

impl Came {
    fn as_str(self) -> &'static str {
        match self {
            Came::Asked => "asked",
            Came::WithOthers => "with_others",
            Came::Hidden => "hidden",
        }
    }
}

struct Listing<'read> {
    own: &'read OwnPackages,
    asked_for_in_bundles: HashSet<&'read str>,
    desktops: &'read [String],
}

#[must_use]
pub(super) fn rows(
    apps: &AppIndex,
    packages: &Packages,
    own: &OwnPackages,
    desktops: &[String],
) -> Vec<Value> {
    let listing = Listing {
        own,
        asked_for_in_bundles: packages.asked_for_in_bundles(own),
        desktops,
    };
    let mut found: Vec<(&Entry, Option<&Package>)> = apps
        .entries()
        .iter()
        .filter(|entry| game::app_id_of_shortcut(&entry.exec).is_none())
        .map(|entry| (entry, owner(entry, packages)))
        .collect();
    found.sort_by_cached_key(|(entry, _)| (name_of(entry).to_lowercase(), entry.id.clone()));
    let mut in_package: HashMap<&str, Vec<&Entry>> = HashMap::new();
    for (entry, package) in &found {
        if let Some(package) = package
            && entry.should_show(desktops)
        {
            in_package
                .entry(&package.record.name)
                .or_default()
                .push(entry);
        }
    }
    found
        .iter()
        .map(|(entry, package)| {
            let beside: &[&Entry] = package
                .and_then(|package| in_package.get(package.record.name.as_str()))
                .map_or(&[], Vec::as_slice);
            listing.row(entry, *package, beside)
        })
        .collect()
}

impl Listing<'_> {
    fn row(&self, entry: &Entry, package: Option<&Package>, beside: &[&Entry]) -> Value {
        let mars = match package {
            Some(package) => self.own.is_needed(&package.record.name),
            None => is_our_own(entry),
        };
        let measured = package.filter(|_| !is_our_own(entry));
        let shares: Vec<&str> = beside
            .iter()
            .filter(|other| measured.is_some() && other.id != entry.id)
            .map(|other| name_of(other))
            .collect();
        json!({
            "id": entry.id,
            "name": name_of(entry),
            "icon": entry.icon,
            "came": self.came(entry, package).as_str(),
            "mars": mars,
            "package": package.map(|package| package.record.name.as_str()),
            "version": measured.map(|package| shown_version(&package.record.version)),
            "bytes": measured.map(|package| package.record.bytes),
            "shares": shares,
            "removable": package.is_some() && !mars,
            "terminal": entry.terminal,
            "themed_browser": browser_colored_by_mars(entry, package),
            "from": match package {
                Some(_) => "package",
                None if is_from_flatpak(entry) => "flatpak",
                None if is_web_app(entry) => "web",
                None => "hand",
            },
        })
    }

    fn came(&self, entry: &Entry, package: Option<&Package>) -> Came {
        if !entry.should_show(self.desktops) {
            return Came::Hidden;
        }
        let Some(Package { record, .. }) = package else {
            return Came::Asked;
        };
        if is_our_own(entry) || self.own.is_optional(&record.name) {
            return Came::Asked;
        }
        if self.own.is_listed_by_a_checkout() && self.own.is_needed(&record.name) {
            return Came::WithOthers;
        }
        if !record.is_dependency || self.asked_for_in_bundles.contains(record.name.as_str()) {
            Came::Asked
        } else {
            Came::WithOthers
        }
    }
}

fn owner<'read>(entry: &Entry, packages: &'read Packages) -> Option<&'read Package> {
    if is_from_flatpak(entry) {
        return None;
    }
    packages.owner_of(&entry.id)
}

fn name_of(entry: &Entry) -> &str {
    if entry.name.is_empty() {
        entry.id.strip_suffix(".desktop").unwrap_or(&entry.id)
    } else {
        &entry.name
    }
}

fn is_our_own(entry: &Entry) -> bool {
    entry.id.starts_with(MARS_APP_ID_PREFIX)
}

fn is_from_flatpak(entry: &Entry) -> bool {
    entry.data_dir.ends_with(FLATPAK_LAUNCHERS)
}

fn browser_colored_by_mars(entry: &Entry, package: Option<&Package>) -> Option<&'static str> {
    let program = entry.executable.rsplit('/').next().unwrap_or_default();
    themed_browser(program).or_else(|| package.and_then(|package| package.themed_browser))
}
