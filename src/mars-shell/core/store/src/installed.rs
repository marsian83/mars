use std::collections::HashMap;

use mars_store_catalog::AppIndex;
use mars_store_catalog::CatalogError;
use serde_json::Value;
use serde_json::json;

use crate::pacman::HeldPackage;
use crate::pacman::InstallReason;
use crate::pacman::LocalPackage;
use crate::pacman::Update;
use crate::pacman::shown_version;
use crate::pages::Pages;

const BYTES_PER_MB: u64 = 1_000_000;
const MB_PER_TENTH_GB: u64 = 100;
const TENTHS_PER_GB: u64 = 10;
const MB_PER_GB: u64 = MB_PER_TENTH_GB * TENTHS_PER_GB;
const UP_TO_DATE: &str = "Up to date";
const ALL_ELSE_UP_TO_DATE: &str = "Everything else is up to date";

pub(crate) struct InstalledPage {
    pub(crate) state: Value,
    pub(crate) rows: Vec<Value>,
    pub(crate) system: Vec<Value>,
}

struct WaitingUpdates {
    count: usize,
    bytes: u64,
    restart: bool,
}

struct Skipped {
    apps: Vec<String>,
    system: usize,
}

impl Pages<'_> {
    pub(crate) fn installed(&self) -> Result<InstalledPage, CatalogError> {
        let packages = &self.live.packages;
        let apps = self.installed_apps_by_package()?;
        let updates = packages.updates();
        let waiting = self.waiting(&updates);
        let (app_updates, system_updates): (Vec<&Update<'_>>, Vec<&Update<'_>>) = updates
            .iter()
            .partition(|update| self.is_listed_app(update.installed, &apps));
        let held = packages.held();
        let (held_apps, held_system): (Vec<&HeldPackage<'_>>, Vec<&HeldPackage<'_>>) = held
            .iter()
            .partition(|held| self.is_listed_app(held.installed, &apps));
        let listed = packages
            .all_installed()
            .filter(|&package| self.is_listed_app(package, &apps));
        let listed = self.rows_by_name(listed.map(|package| package.name), &apps)?;
        let mut rows = self.rows_by_name(
            app_updates.iter().map(|update| update.installed.name),
            &apps,
        )?;
        let held_rows = self.held_rows(&held_apps, &apps)?;
        let skipped = Skipped {
            apps: held_rows.iter().map(named_version).collect(),
            system: held_system.len(),
        };
        let state = json!({
            "count": listed.len(),
            "updates": {
                "count": waiting.count,
                "apps": rows.len(),
                "system": system_updates.len(),
                "bytes": waiting.bytes,
                "restart": waiting.restart,
            },
            "held": {
                "apps": held_rows.len(),
                "system": held_system.len(),
            },
            "summary": summary(&waiting, &skipped),
        });
        rows.extend(held_rows);
        rows.extend(listed);
        let system = system_updates
            .into_iter()
            .map(system_update_row)
            .chain(held_system.into_iter().map(held_system_row))
            .collect();
        Ok(InstalledPage {
            state,
            rows,
            system,
        })
    }

    fn waiting(&self, updates: &[Update<'_>]) -> WaitingUpdates {
        WaitingUpdates {
            count: updates.len(),
            bytes: updates.iter().map(|update| update.download_size).sum(),
            restart: updates
                .iter()
                .any(|update| self.live.restart.needs_restart(update.installed.name)),
        }
    }

    fn held_rows(
        &self,
        held: &[&HeldPackage<'_>],
        apps: &HashMap<&str, AppIndex>,
    ) -> Result<Vec<Value>, CatalogError> {
        let held_by_name: HashMap<&str, &HeldPackage<'_>> = held
            .iter()
            .map(|&held| (held.installed.name, held))
            .collect();
        let mut rows = self.rows_by_name(held.iter().map(|held| held.installed.name), apps)?;
        for row in &mut rows {
            let versions = row["package"]
                .as_str()
                .and_then(|package| held_by_name.get(package))
                .copied()
                .map(held_versions);
            row["held"] = json!(versions);
        }
        Ok(rows)
    }

    fn is_listed_app(&self, package: LocalPackage<'_>, apps: &HashMap<&str, AppIndex>) -> bool {
        apps.contains_key(package.name)
            || (package.reason == InstallReason::Explicit
                && self.live.packages.is_foreign(package.name))
    }

    fn installed_apps_by_package(&self) -> Result<HashMap<&str, AppIndex>, CatalogError> {
        let mut apps = HashMap::new();
        for index in self.catalog.app_indexes() {
            let package = self.catalog.app(index)?.package;
            if self.live.packages.installed(package).is_some() {
                apps.entry(package).or_insert(index);
            }
        }
        Ok(apps)
    }

    fn rows_by_name<'name>(
        &self,
        packages: impl Iterator<Item = &'name str>,
        apps: &HashMap<&str, AppIndex>,
    ) -> Result<Vec<Value>, CatalogError> {
        let mut rows = Vec::new();
        for package in packages {
            let mut row = match apps.get(package) {
                Some(&index) => self.app_row(index)?,
                None => self.package_row(package)?,
            };
            row["size"] = json!(
                self.live
                    .packages
                    .installed(package)
                    .map(|installed| installed.installed_size)
            );
            row["removable"] = json!(self.live.is_removable(package));
            rows.push(row);
        }
        rows.sort_by_cached_key(|row| row["name"].as_str().unwrap_or_default().to_lowercase());
        Ok(rows)
    }
}

fn system_update_row(update: &Update<'_>) -> Value {
    json!({
        "id": update.installed.name,
        "name": update.installed.name,
        "from": update.installed.version,
        "to": update.to,
    })
}

fn held_system_row(held: &HeldPackage<'_>) -> Value {
    json!({
        "id": held.installed.name,
        "name": held.installed.name,
        "from": shown_version(held.installed.version),
        "to": shown_version(held.undone),
        "held": true,
    })
}

fn held_versions(held: &HeldPackage<'_>) -> Value {
    json!({
        "undone": shown_version(held.undone),
        "offered": shown_version(held.offered),
        "installed": shown_version(held.installed.version),
    })
}

fn named_version(row: &Value) -> String {
    let name = row["name"].as_str().unwrap_or_default();
    let version = row["held"]["undone"].as_str().unwrap_or_default();
    format!("{name} {version}")
}

fn summary(waiting: &WaitingUpdates, skipped: &Skipped) -> String {
    let Some(skipped) = skipped.words() else {
        return waiting.summary();
    };
    if waiting.count == 0 {
        return format!("{skipped}. {ALL_ELSE_UP_TO_DATE}.");
    }
    format!("{} · {skipped}", waiting.summary())
}

impl WaitingUpdates {
    fn summary(&self) -> String {
        if self.count == 0 {
            return UP_TO_DATE.to_string();
        }
        let updates = if self.count == 1 {
            "1 update".to_string()
        } else {
            format!("{} updates", self.count)
        };
        let restart = if self.restart {
            "restart needed"
        } else {
            "no restart needed"
        };
        format!("{updates} · {} · {restart}", size_text(self.bytes))
    }
}

impl Skipped {
    fn words(&self) -> Option<String> {
        let skipped = self.apps.len() + self.system;
        match (self.apps.as_slice(), skipped) {
            (_, 0) => None,
            ([], 1) => Some("1 system package is skipped".to_string()),
            ([], _) => Some(format!("{skipped} system packages are skipped")),
            ([only], 1) => Some(format!("{only} is skipped")),
            ([first, second], 2) => Some(format!("{first} and {second} are skipped")),
            ([first, ..], _) => Some(format!("{first} and {} more are skipped", skipped - 1)),
        }
    }
}

#[must_use]
pub(crate) fn size_text(bytes: u64) -> String {
    let megabytes = bytes.div_ceil(BYTES_PER_MB);
    if megabytes < MB_PER_GB {
        return format!("{megabytes} MB");
    }
    let tenths = (megabytes + MB_PER_TENTH_GB / 2) / MB_PER_TENTH_GB;
    format!("{}.{} GB", tenths / TENTHS_PER_GB, tenths % TENTHS_PER_GB)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn updates_summary(count: usize, bytes: u64, restart: bool) -> String {
        WaitingUpdates {
            count,
            bytes,
            restart,
        }
        .summary()
    }

    #[test]
    fn summary_counts_updates_and_says_whether_to_restart() {
        assert_eq!(updates_summary(0, 0, false), "Up to date");
        assert_eq!(
            updates_summary(1, 84_000_000, false),
            "1 update · 84 MB · no restart needed"
        );
        assert_eq!(
            updates_summary(12, 340_000_000, true),
            "12 updates · 340 MB · restart needed"
        );
    }

    fn skipped(apps: &[&str], system: usize) -> Skipped {
        Skipped {
            apps: apps.iter().map(|app| (*app).to_string()).collect(),
            system,
        }
    }

    fn waiting(count: usize) -> WaitingUpdates {
        WaitingUpdates {
            count,
            bytes: 84_000_000,
            restart: false,
        }
    }

    #[test]
    fn skipped_packages_are_named_while_few_and_counted_after() {
        assert_eq!(skipped(&[], 0).words(), None);
        assert_eq!(
            skipped(&["Firefox 146.0-1"], 0).words().unwrap(),
            "Firefox 146.0-1 is skipped"
        );
        assert_eq!(
            skipped(&["Firefox 146.0-1", "GIMP 3.1-1"], 0)
                .words()
                .unwrap(),
            "Firefox 146.0-1 and GIMP 3.1-1 are skipped"
        );
        assert_eq!(
            skipped(&["Firefox 146.0-1", "GIMP 3.1-1", "Inkscape 1.4-1"], 0)
                .words()
                .unwrap(),
            "Firefox 146.0-1 and 2 more are skipped"
        );
        assert_eq!(
            skipped(&["Firefox 146.0-1"], 2).words().unwrap(),
            "Firefox 146.0-1 and 2 more are skipped"
        );
        assert_eq!(
            skipped(&[], 1).words().unwrap(),
            "1 system package is skipped"
        );
        assert_eq!(
            skipped(&[], 3).words().unwrap(),
            "3 system packages are skipped"
        );
    }

    #[test]
    fn the_summary_says_what_is_skipped_after_the_updates_or_instead_of_them() {
        let firefox = skipped(&["Firefox 146.0-1"], 0);
        assert_eq!(
            summary(&waiting(1), &firefox),
            "1 update · 84 MB · no restart needed · Firefox 146.0-1 is skipped"
        );
        assert_eq!(
            summary(&waiting(0), &firefox),
            "Firefox 146.0-1 is skipped. Everything else is up to date."
        );
        assert_eq!(
            summary(&waiting(0), &skipped(&["Firefox 146.0", "GIMP 3.1"], 0)),
            "Firefox 146.0 and GIMP 3.1 are skipped. Everything else is up to date."
        );
        assert_eq!(summary(&waiting(0), &skipped(&[], 0)), "Up to date");
    }

    #[test]
    fn sizes_round_up_to_megabytes_and_tenths_of_a_gigabyte() {
        assert_eq!(size_text(300_000), "1 MB");
        assert_eq!(size_text(340_200_000), "341 MB");
        assert_eq!(size_text(1_250_000_000), "1.3 GB");
        assert_eq!(size_text(12_000_000_000), "12.0 GB");
    }
}
