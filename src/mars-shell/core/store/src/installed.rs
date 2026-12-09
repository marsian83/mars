use std::collections::HashMap;

use mars_store_catalog::AppIndex;
use mars_store_catalog::CatalogError;
use serde_json::Value;
use serde_json::json;

use crate::pacman::HeldPackage;
use crate::pacman::InstallReason;
use crate::pacman::LocalPackage;
use crate::pacman::Update;
use crate::pages::Pages;

const BYTES_PER_MB: u64 = 1_000_000;
const MB_PER_TENTH_GB: u64 = 100;
const TENTHS_PER_GB: u64 = 10;
const MB_PER_GB: u64 = MB_PER_TENTH_GB * TENTHS_PER_GB;
const UP_TO_DATE: &str = "Up to date";
const HELD_REASON: &str = "Held: the undone update brought it, and it waits for a newer version";

pub(crate) struct InstalledPage {
    pub(crate) state: Value,
    pub(crate) rows: Vec<Value>,
    pub(crate) system: Vec<Value>,
}

struct WaitingUpdates {
    count: usize,
    bytes: u64,
    restart: bool,
    held: usize,
}

impl Pages<'_> {
    pub(crate) fn installed(&self) -> Result<InstalledPage, CatalogError> {
        let packages = &self.live.packages;
        let apps = self.installed_apps_by_package()?;
        let updates = packages.updates();
        let held = packages.held();
        let waiting = WaitingUpdates {
            count: updates.len(),
            bytes: updates.iter().map(|update| update.download_size).sum(),
            restart: updates
                .iter()
                .any(|update| self.live.restart.needs_restart(update.installed.name)),
            held: held.len(),
        };
        let (app_updates, system_updates): (Vec<&Update<'_>>, Vec<&Update<'_>>) = updates
            .iter()
            .partition(|update| self.is_listed_app(update.installed, &apps));
        let listed = packages
            .all_installed()
            .filter(|&package| self.is_listed_app(package, &apps));
        let listed = self.rows_by_name(listed.map(|package| package.name), &apps)?;
        let mut rows = self.rows_by_name(
            app_updates.iter().map(|update| update.installed.name),
            &apps,
        )?;
        let state = json!({
            "count": listed.len(),
            "updates": {
                "count": waiting.count,
                "apps": rows.len(),
                "system": system_updates.len(),
                "bytes": waiting.bytes,
                "restart": waiting.restart,
            },
            "held": held.iter().map(held_row).collect::<Vec<_>>(),
            "summary": waiting.summary(),
        });
        rows.extend(listed);
        Ok(InstalledPage {
            state,
            rows,
            system: system_updates.into_iter().map(system_update_row).collect(),
        })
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

fn held_row(held: &HeldPackage<'_>) -> Value {
    json!({
        "id": held.installed.name,
        "name": held.installed.name,
        "version": held.installed.version,
        "offered": held.offered,
        "text": HELD_REASON,
    })
}

impl WaitingUpdates {
    fn summary(&self) -> String {
        let waiting = self.waiting_summary();
        match self.held {
            0 => waiting,
            held => format!("{waiting} · {held} held"),
        }
    }

    fn waiting_summary(&self) -> String {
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

    fn summary(count: usize, bytes: u64, restart: bool) -> String {
        WaitingUpdates {
            count,
            bytes,
            restart,
            held: 0,
        }
        .summary()
    }

    #[test]
    fn summary_says_how_many_packages_are_held() {
        let waiting = WaitingUpdates {
            count: 0,
            bytes: 0,
            restart: false,
            held: 2,
        };
        assert_eq!(waiting.summary(), "Up to date · 2 held");
    }

    #[test]
    fn summary_counts_updates_and_says_whether_to_restart() {
        assert_eq!(summary(0, 0, false), "Up to date");
        assert_eq!(
            summary(1, 84_000_000, false),
            "1 update · 84 MB · no restart needed"
        );
        assert_eq!(
            summary(12, 340_000_000, true),
            "12 updates · 340 MB · restart needed"
        );
    }

    #[test]
    fn sizes_round_up_to_megabytes_and_tenths_of_a_gigabyte() {
        assert_eq!(size_text(300_000), "1 MB");
        assert_eq!(size_text(340_200_000), "341 MB");
        assert_eq!(size_text(1_250_000_000), "1.3 GB");
        assert_eq!(size_text(12_000_000_000), "12.0 GB");
    }
}
