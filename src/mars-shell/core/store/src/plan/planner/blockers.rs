use std::path::Path;

use serde_json::Value;
use serde_json::json;
use thiserror::Error;

use super::super::broken_need::BrokenNeed;
use super::super::broken_need::BrokenNeeds;
use super::super::broken_need::Cause;
use super::super::db_without::DbWithout;
use super::super::pacman_print;
use super::super::pacman_print::PrintError;
use super::super::pacman_print::Printed;
use super::super::pacman_print::Transaction;
use super::PlanError;
use super::change::Change;
use crate::live;
use crate::pacman::PackageDbs;
use crate::part_of_mars::PartOfMars;

#[derive(Debug, Default)]
pub(super) struct Blockers {
    needs: Vec<BrokenNeed>,
}

#[derive(Debug, Error)]
#[error("{needs} {advice}")]
pub(crate) struct Blocked {
    needs: BrokenNeeds,
    advice: Advice,
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
enum Advice {
    #[error("This usually clears up by itself. Try again later.")]
    Wait,
    #[error("Choose Update all in the Store: it can remove what's in the way.")]
    UpdateAll,
    #[error("If you don't use it, remove it, then try again.")]
    Remove,
}

impl Blockers {
    pub(super) fn update_all_without(
        needs: BrokenNeeds,
        dbs: &PackageDbs,
        db_path: &Path,
    ) -> Result<(Vec<Printed>, Blockers), PlanError> {
        let mars = PartOfMars::read(&live::pacman_db_folder());
        let mut blockers = Blockers::default();
        let mut found = needs.clone();
        loop {
            if !found.all().all(|need| may_go(need, dbs, &mars)) || !blockers.took_in(&found) {
                return Err(explained(needs, &Change::UpdateAll, dbs));
            }
            match pacman_print::printed(db_path, Transaction::RemoveOnly(&blockers.names())) {
                Ok(_) => break,
                Err(PrintError::Breaks(needed_by)) => found = needed_by,
                Err(error) => return Err(error.into()),
            }
        }
        let without =
            DbWithout::linked(db_path, &blockers.folders(dbs)).map_err(PlanError::Without)?;
        let printed = pacman_print::printed(without.path(), Transaction::UpdateAll { also: &[] })?;
        if printed.is_empty() {
            return Err(explained(needs, &Change::UpdateAll, dbs));
        }
        Ok((printed, blockers))
    }

    fn took_in(&mut self, found: &BrokenNeeds) -> bool {
        let known = self.needs.len();
        for need in found.all() {
            if self.needs.iter().all(|known| known.package != need.package) {
                self.needs.push(need.clone());
            }
        }
        self.needs.len() > known
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.needs.iter().map(|need| need.package.clone()).collect()
    }

    pub(super) fn installed_size(&self, dbs: &PackageDbs) -> u64 {
        self.needs
            .iter()
            .filter_map(|need| dbs.installed(&need.package))
            .map(|package| package.installed_size)
            .sum()
    }

    pub(super) fn to_json(&self, dbs: &PackageDbs) -> Value {
        self.needs
            .iter()
            .map(|need| {
                let (blocks, goes) = match &need.cause {
                    Cause::Updating(name) => (name, false),
                    Cause::Removing(name) | Cause::Missing(name) => (name, true),
                };
                json!({
                    "name": need.package,
                    "version": dbs.installed(&need.package).map(|package| package.version),
                    "blocks": blocks,
                    "goes": goes,
                    "app": !dbs.launchers(&need.package).is_empty(),
                })
            })
            .collect()
    }

    fn folders(&self, dbs: &PackageDbs) -> Vec<String> {
        self.needs
            .iter()
            .filter_map(|need| dbs.installed(&need.package))
            .map(|package| format!("{}-{}", package.name, package.version))
            .collect()
    }
}

pub(super) fn explained(needs: BrokenNeeds, change: &Change, dbs: &PackageDbs) -> PlanError {
    if needs
        .all()
        .any(|need| matches!(need.cause, Cause::Missing(_)))
        || change.removes()
    {
        return PlanError::Pacman(PrintError::Breaks(needs));
    }
    let mars = PartOfMars::read(&live::pacman_db_folder());
    let advice = if !needs.all().all(|need| may_go(need, dbs, &mars)) {
        Advice::Wait
    } else if matches!(change, Change::UpdateAll) {
        Advice::Remove
    } else {
        Advice::UpdateAll
    };
    PlanError::Blocked(Blocked { needs, advice })
}

fn may_go(need: &BrokenNeed, dbs: &PackageDbs, mars: &PartOfMars) -> bool {
    !matches!(need.cause, Cause::Missing(_))
        && dbs.is_foreign(&need.package)
        && mars.lets_remove(&need.package)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLDTIDE: &str = "%NAME%\noldtide\n\n%VERSION%\n1.0-1\n\n%SIZE%\n4000\n\n";
    const FIREFOX: &str = "%NAME%\nfirefox\n\n%VERSION%\n145.0-1\n\n";
    const OFFERED: &str = "%NAME%\nfirefox\n\n%VERSION%\n146.0-1\n\n";

    fn dbs() -> PackageDbs {
        PackageDbs::of_descs(
            &[("oldtide-1.0-1", OLDTIDE), ("firefox-145.0-1", FIREFOX)],
            &[("firefox-146.0-1", OFFERED)],
        )
    }

    fn broken_for(package: &str) -> BrokenNeeds {
        BrokenNeeds::told_in(&format!(
            ":: installing libtide (2.0-1) breaks dependency 'libtide.so=1-64' required by {package}\n"
        ))
        .unwrap()
    }

    #[test]
    fn only_a_package_no_repository_has_may_go() {
        let mars = PartOfMars::default();
        let goes = |needs: &BrokenNeeds| needs.all().all(|need| may_go(need, &dbs(), &mars));
        assert!(goes(&broken_for("oldtide")));
        assert!(!goes(&broken_for("firefox")));
        let missing =
            BrokenNeeds::told_in(":: unable to satisfy dependency 'b=1' required by oldtide\n")
                .unwrap();
        assert!(!goes(&missing));
    }

    #[test]
    fn a_blocker_a_repository_has_is_waited_for_and_never_said_to_be_removed() {
        let said = explained(broken_for("firefox"), &Change::UpdateAll, &dbs()).message();
        assert_eq!(
            said,
            "Can't update libtide: firefox needs the version you have now. \
             This usually clears up by itself. Try again later."
        );
    }

    #[test]
    fn anything_but_update_all_points_to_it() {
        let said = explained(broken_for("oldtide"), &Change::Repair, &dbs()).message();
        assert!(said.ends_with("Choose Update all in the Store: it can remove what's in the way."));
        let said = explained(broken_for("oldtide"), &Change::UpdateAll, &dbs()).message();
        assert!(said.ends_with("If you don't use it, remove it, then try again."));
    }

    #[test]
    fn a_package_already_taken_in_adds_nothing() {
        let mut blockers = Blockers::default();
        assert!(blockers.took_in(&broken_for("oldtide")));
        assert!(!blockers.took_in(&broken_for("oldtide")));
        assert_eq!(blockers.names(), ["oldtide"]);
    }

    #[test]
    fn a_blocker_is_sent_with_what_it_blocks_and_counts_its_size() {
        let blockers = Blockers {
            needs: broken_for("oldtide").all().cloned().collect(),
        };
        assert_eq!(
            blockers.to_json(&dbs()),
            json!([{"name": "oldtide", "version": "1.0-1", "blocks": "libtide", "goes": false,
                    "app": false}])
        );
        assert_eq!(blockers.installed_size(&dbs()), 4000);
        assert_eq!(blockers.folders(&dbs()), ["oldtide-1.0-1"]);
    }
}
