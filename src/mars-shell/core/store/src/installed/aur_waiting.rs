use std::collections::BTreeMap;

use crate::aur::AurWaiting;
use crate::aur::Newer;
use crate::pacman::PackageDbs;

const UNREAD_MARK: &str = "Couldn't read the update";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WaitingAurApp {
    pub(crate) base: String,
    pub(crate) packages: Vec<String>,
    pub(crate) to: String,
    pub(crate) mark: Option<String>,
    pub(crate) unread: bool,
}

#[must_use]
pub(crate) fn package_shown(packages: &[String], is_app: impl Fn(&str) -> bool) -> Option<&str> {
    packages
        .iter()
        .find(|package| is_app(package))
        .or_else(|| packages.first())
        .map(String::as_str)
}

#[must_use]
pub(super) fn not_compared_yet(
    newer: Vec<Newer>,
    shown_before: &[WaitingAurApp],
) -> Vec<WaitingAurApp> {
    let mut by_base: BTreeMap<String, WaitingAurApp> = BTreeMap::new();
    for Newer { package, base, to } in newer {
        by_base
            .entry(base)
            .or_insert_with_key(|base| {
                let same_version = shown_before
                    .iter()
                    .find(|app| app.base == *base && app.to == to);
                WaitingAurApp {
                    base: base.clone(),
                    packages: Vec::new(),
                    mark: same_version.and_then(|app| app.mark.clone()),
                    unread: same_version.is_some_and(|app| app.unread),
                    to,
                }
            })
            .packages
            .push(package);
    }
    by_base.into_values().collect()
}

#[must_use]
pub(super) fn compared(waiting: &AurWaiting, shown_before: &[WaitingAurApp]) -> Vec<WaitingAurApp> {
    let is_unread = |package: &String| waiting.unread.contains(package);
    let not_read = shown_before
        .iter()
        .filter(|app| app.packages.iter().any(is_unread))
        .map(|app| WaitingAurApp {
            mark: Some(UNREAD_MARK.to_string()),
            unread: true,
            ..app.clone()
        });
    waiting
        .updates
        .iter()
        .map(|update| WaitingAurApp {
            mark: update.mark(),
            base: update.base.clone(),
            packages: update.packages.clone(),
            to: update.to.clone(),
            unread: false,
        })
        .chain(not_read)
        .collect()
}

impl WaitingAurApp {
    #[must_use]
    pub(super) fn still_waits(&self, packages: &PackageDbs) -> bool {
        still_waits(&self.packages, &self.to, packages)
    }
}

#[must_use]
pub(crate) fn still_waits(update_of: &[String], to: &str, packages: &PackageDbs) -> bool {
    update_of
        .iter()
        .any(|name| packages.takes_from_aur(name, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aur::AurPlan;
    use crate::aur::AurUpdate;
    use crate::aur::ScriptChange;

    fn newer(package: &str, base: &str, to: &str) -> Newer {
        Newer {
            package: package.to_string(),
            base: base.to_string(),
            to: to.to_string(),
        }
    }

    fn app(base: &str, packages: &[&str], to: &str, mark: Option<&str>) -> WaitingAurApp {
        WaitingAurApp {
            base: base.to_string(),
            packages: packages.iter().map(|name| (*name).to_string()).collect(),
            to: to.to_string(),
            mark: mark.map(String::from),
            unread: false,
        }
    }

    fn update(base: &str, to: &str, change: ScriptChange) -> AurUpdate {
        AurUpdate {
            base: base.to_string(),
            packages: vec![base.to_string()],
            from: "1.0-1".to_string(),
            to: to.to_string(),
            maintainer: None,
            commit: "1111111111111111111111111111111111111111".to_string(),
            change,
            files: Vec::new(),
            plan: AurPlan::default(),
            also_builds: Vec::new(),
        }
    }

    #[test]
    fn packages_of_one_base_are_one_app_that_keeps_the_mark_of_the_same_version() {
        let marked = [
            app("tool", &["tool"], "2.0-1", Some("Build script changed")),
            app(
                "notekeep-bin",
                &["notekeep-bin"],
                "2.4-1",
                Some("Can't compare"),
            ),
        ];
        let found = vec![
            newer("tool", "tool", "2.0-1"),
            newer("tool-cli", "tool", "2.0-1"),
            newer("notekeep-bin", "notekeep-bin", "2.5-1"),
        ];
        assert_eq!(
            not_compared_yet(found, &marked),
            [
                app("notekeep-bin", &["notekeep-bin"], "2.5-1", None),
                app(
                    "tool",
                    &["tool", "tool-cli"],
                    "2.0-1",
                    Some("Build script changed")
                ),
            ]
        );
    }

    #[test]
    fn an_update_that_could_not_be_read_stays_listed_and_says_so() {
        let before = [
            app("tool", &["tool"], "2.0-1", None),
            app("tidechart", &["tidechart"], "0.9.3-1", None),
            app("gone", &["gone"], "3-1", None),
        ];
        let waiting = AurWaiting {
            updates: vec![update("tool", "2.0-1", ScriptChange::BuildScriptChanged)],
            unread: vec!["tidechart".to_string()],
        };
        assert_eq!(
            compared(&waiting, &before),
            [
                app("tool", &["tool"], "2.0-1", Some("Build script changed")),
                WaitingAurApp {
                    unread: true,
                    ..app("tidechart", &["tidechart"], "0.9.3-1", Some(UNREAD_MARK))
                },
            ]
        );
    }

    #[test]
    fn an_update_installed_in_the_meantime_no_longer_waits() {
        let installed = |version: &str| {
            let desc = format!("%NAME%\ntool\n\n%VERSION%\n{version}\n\n");
            PackageDbs::of_descs(&[("tool", desc.as_str())], &[])
        };
        let tool = app("tool", &["tool"], "2.0-1", None);
        assert!(tool.still_waits(&installed("1.0-1")));
        assert!(!tool.still_waits(&installed("2.0-1")));
        assert!(!tool.still_waits(&PackageDbs::default()));
    }

    #[test]
    fn the_app_among_a_bases_packages_is_the_one_shown() {
        let packages = ["tool-cli", "tool"].map(String::from);
        assert_eq!(
            package_shown(&packages, |name| name == "tool"),
            Some("tool")
        );
        assert_eq!(package_shown(&packages, |_| false), Some("tool-cli"));
        assert_eq!(package_shown(&[], |_| true), None);
    }
}
