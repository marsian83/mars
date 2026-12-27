use std::collections::HashSet;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;

use mars_pacman::Relation;
use mars_store_catalog::Source;
use serde_json::Value;
use serde_json::json;

use super::news;
use super::news::ArchNews;
use super::pacman_print;
use super::pacman_print::PrintError;
use super::pacman_print::Printed;
use super::pacman_print::Transaction;
use super::private_sync::PrivateSync;
use crate::aur;
use crate::aur::AurPlan;
use crate::aur::AurPlanError;
use crate::aur::AurRecord;
use crate::aur::vaur::Filter;
use crate::pacman::PackageDbs;
use crate::pacman::last_full_upgrade;
use crate::pacman::shown_version;
use crate::restart_rule::RestartRule;
use blockers::Blockers;
use errors::PlanError;
use errors::SYSTEM_ROOT;
use replaced::Builds;
use replaced::Replaced;
use rows::AurParts;
use rows::PackageRow;
use rows::Reason;
use rows::aur_rows;
use rows::package_row;
use services::Services;

mod aur_offer;
mod blockers;
mod change;
mod companions;
mod errors;
mod kept_plans;
mod replaced;
mod rows;
mod services;
#[cfg(test)]
mod tests;

pub(crate) use aur_offer::AurChoice;
pub(crate) use aur_offer::AurOffer;
pub(crate) use aur_offer::is_update_all;
pub(crate) use aur_offer::kept_update_all;
pub(crate) use aur_offer::removes_blockers;
pub(crate) use change::Change;
pub(crate) use errors::ChoiceError;
pub(crate) use kept_plans::KeptPlan;
pub(crate) use kept_plans::KeptPlans;

const PACNEW_NOT_COUNTED_YET: u32 = 0;

pub(crate) struct Planned {
    pub(crate) call: u64,
    pub(crate) plan: Result<Value, PlanError>,
    pub(crate) offer: Option<Arc<AurOffer>>,
}

pub(crate) struct Planner {
    asks: Sender<Ask>,
}

struct Ask {
    call: u64,
    question: Question,
}

enum Question {
    Plan(Box<Change>, Filter),
    ChooseAur(AurChoice),
}

struct Planning {
    sync: PrivateSync,
    news: ArchNews,
    restart: RestartRule,
}

#[derive(Default)]
struct RepoChanges {
    printed: Vec<Printed>,
    behind: bool,
    build_tools: HashSet<String>,
    aur: AurPlan,
    named_past_holds: Vec<String>,
    blockers: Blockers,
}

struct NewsCheck {
    notes: Vec<Value>,
    checked: bool,
}

impl Planner {
    pub(crate) fn started(planned: impl Fn(Planned) + Send + 'static) -> Planner {
        let (asks, asked) = mpsc::channel();
        thread::Builder::new()
            .name("plan".to_string())
            .spawn(move || plan_until_dropped(&asked, &planned))
            .expect("the process can start one plan thread");
        Planner { asks }
    }

    pub(crate) fn plan(&self, call: u64, change: Change, filter: Filter) {
        self.ask(call, Question::Plan(Box::new(change), filter));
    }

    pub(crate) fn choose_aur(&self, call: u64, choice: AurChoice) {
        self.ask(call, Question::ChooseAur(choice));
    }

    fn ask(&self, call: u64, question: Question) {
        self.asks
            .send(Ask { call, question })
            .expect("the plan thread runs until its Planner drops");
    }
}

fn plan_until_dropped(asked: &Receiver<Ask>, planned: &impl Fn(Planned)) {
    let mut planning = Planning {
        sync: PrivateSync::in_cache(),
        news: ArchNews::default(),
        restart: RestartRule::of_running_kernel(),
    };
    let mut waiting = VecDeque::new();
    while let Some(Ask { call, question }) = next_ask(asked, &mut waiting) {
        let (plan, offer) = match question {
            Question::Plan(change, filter) => (planning.plan(&change, filter), None),
            Question::ChooseAur(_) if waiting.iter().any(Ask::is_choice) => {
                (Err(ChoiceError::Superseded.into()), None)
            }
            Question::ChooseAur(choice) => (planning.plan_with_aur(&choice), Some(choice.offer)),
        };
        planned(Planned { call, plan, offer });
    }
}

fn next_ask(asked: &Receiver<Ask>, waiting: &mut VecDeque<Ask>) -> Option<Ask> {
    if waiting.is_empty() {
        waiting.push_back(asked.recv().ok()?);
    }
    waiting.extend(asked.try_iter());
    waiting.pop_front()
}

impl Ask {
    fn is_choice(&self) -> bool {
        matches!(self.question, Question::ChooseAur(_))
    }
}

impl Planning {
    fn plan(&mut self, change: &Change, filter: Filter) -> Result<Value, PlanError> {
        if change.removes() {
            self.sync.linked_to_local()?;
        } else {
            self.sync.refreshed()?;
        }
        let dbs = PackageDbs::read(self.sync.db_path())?;
        let changes = self
            .repo_changes(change, &dbs)
            .map_err(|error| error.explained(change, &dbs))?;
        self.described(change, &changes, &dbs, filter)
    }

    fn plan_with_aur(&mut self, choice: &AurChoice) -> Result<Value, PlanError> {
        let dbs = PackageDbs::read(self.sync.db_path())?;
        let changes = self
            .update_all_building(choice.builds.clone())
            .map_err(|error| error.explained(&Change::UpdateAll, &dbs))?;
        let mut plan = self.described(&Change::UpdateAll, &changes, &dbs, choice.filter)?;
        choice.put_into(&mut plan);
        Ok(plan)
    }

    fn described(
        &mut self,
        change: &Change,
        changes: &RepoChanges,
        dbs: &PackageDbs,
        filter: Filter,
    ) -> Result<Value, PlanError> {
        filter.check(&changes.aur)?;
        let mut rows: Vec<PackageRow> = changes
            .printed
            .iter()
            .map(|printed| package_row(printed, change, changes, dbs))
            .collect();
        rows.extend(aur_rows(&changes.aur, change, dbs));
        let replaced = Replaced::by(change, &changes.printed, dbs);
        replaced.runs_with(change, changes.builds())?;
        let download: u64 = rows.iter().map(|row| row.download).sum();
        let installed_delta = replaced
            .taken_from(rows.iter().map(|row| row.installed_delta).sum())
            .saturating_sub_unsigned(changes.blockers.installed_size(dbs));
        let free = free_bytes()?;
        let needed = download.saturating_add(installed_delta.max(0).unsigned_abs());
        let restart = !change.removes() && self.any_needs_restart(rows.iter());
        let system_first = changes.behind.then(|| self.system_first(&rows));
        let news = if changes.behind || matches!(change, Change::UpdateAll | Change::Repair) {
            self.news_check(dbs)
        } else {
            NewsCheck {
                notes: Vec::new(),
                checked: true,
            }
        };
        let aur = AurParts::of(&changes.aur, filter);
        let services = Services::planned(change, &rows);
        Ok(json!({
            "kind": change.kind_name(),
            "vaur": filter == Filter::Vaur,
            "ends_holds": change.ends_holds(),
            "held": changes.holds_ended(change),
            "title": change.title(),
            "apps": change.apps(),
            "packages": rows.iter().map(PackageRow::to_json).collect::<Vec<Value>>(),
            "replaces": replaced.names,
            "removes": changes.blockers.to_json(dbs),
            "aur_waits": false,
            "services": services.to_json(),
            "download": download,
            "installed_delta": installed_delta,
            "free": free,
            "enough_space": free >= needed,
            "restart": restart,
            "system_first": system_first,
            "aur": aur.builds,
            "first_aur": aur.first_time,
            "aur_updates": [],
            "aur_unread": [],
            "aur_checked": true,
            "aur_checking": false,
            "aur_chosen": [],
            "news": news.notes,
            "news_checked": news.checked,
            "pacnew": PACNEW_NOT_COUNTED_YET,
        }))
    }

    fn repo_changes(&self, change: &Change, dbs: &PackageDbs) -> Result<RepoChanges, PlanError> {
        let db_path = self.sync.db_path();
        if let Change::Install(target) = change {
            if target.source == Source::Aur {
                return self.aur_changes(&target.package, target.aur.as_ref(), &[], dbs);
            }
            if let Some(with) = target.aur_with.as_deref() {
                match self.companion_changes(with, &target.repo_targets, dbs) {
                    Ok(Some(changes)) => return Ok(changes),
                    Ok(None) => {}
                    Err(error) => log::warn!("store: {} without {with}: {error}", target.name),
                }
            }
        }
        let transaction = match change {
            Change::Install(_) => Transaction::Install(change.targets()),
            Change::InstallAnyway(_) => return self.changes_past_holds(change, dbs),
            Change::InstallPackages(_) => {
                return Ok(RepoChanges {
                    printed: pacman_print::printed(
                        db_path,
                        Transaction::UpdateAll {
                            also: change.targets(),
                        },
                    )?,
                    behind: true,
                    ..RepoChanges::default()
                });
            }
            Change::Remove(_) | Change::RemovePackages(_) => Transaction::Remove(change.targets()),
            Change::UpdateAll => return self.update_all_changes(dbs),
            Change::Repair => Transaction::UpdateAll { also: &[] },
        };
        let installing = matches!(change, Change::Install(_));
        match pacman_print::printed(db_path, transaction) {
            Err(PrintError::Breaks(_)) if installing => {}
            Err(error) => return Err(error.into()),
            Ok(printed)
                if installing && is_behind(&printed, |name| dbs.installed(name).is_some()) => {}
            Ok(printed) => {
                return Ok(RepoChanges {
                    printed,
                    ..RepoChanges::default()
                });
            }
        }
        Ok(RepoChanges {
            printed: pacman_print::printed(
                db_path,
                Transaction::UpdateAll {
                    also: change.targets(),
                },
            )?,
            behind: true,
            ..RepoChanges::default()
        })
    }

    fn update_all_changes(&self, dbs: &PackageDbs) -> Result<RepoChanges, PlanError> {
        let db_path = self.sync.db_path();
        let (printed, blockers) =
            match pacman_print::printed(db_path, Transaction::UpdateAll { also: &[] }) {
                Ok(printed) => (printed, Blockers::default()),
                Err(PrintError::Breaks(needs)) => {
                    Blockers::update_all_without(needs, dbs, db_path)?
                }
                Err(error) => return Err(error.into()),
            };
        Ok(RepoChanges {
            printed,
            blockers,
            ..RepoChanges::default()
        })
    }

    fn changes_past_holds(
        &self,
        change: &Change,
        dbs: &PackageDbs,
    ) -> Result<RepoChanges, PlanError> {
        let db_path = self.sync.db_path();
        let resolved =
            pacman_print::printed_past_holds(db_path, Transaction::Install(change.targets()))?;
        let named = named_past_holds(change, &resolved, |name, version| {
            dbs.holds_back(name, version)
        });
        Ok(RepoChanges {
            printed: pacman_print::printed(db_path, Transaction::UpdateAll { also: &named })?,
            behind: true,
            named_past_holds: named,
            ..RepoChanges::default()
        })
    }

    fn companion_changes(
        &self,
        with: &str,
        repo_targets: &[String],
        dbs: &PackageDbs,
    ) -> Result<Option<RepoChanges>, PlanError> {
        if dbs.installed(with).is_some() {
            return Ok(None);
        }
        let record = aur::info(&[with])
            .map_err(AurPlanError::from)?
            .into_iter()
            .next()
            .ok_or_else(|| AurPlanError::NotInAur(with.to_string()))?;
        if record
            .provides
            .iter()
            .any(|provided| dbs.installed(Relation::of(provided).name).is_some())
        {
            return Ok(None);
        }
        self.aur_changes(with, Some(&record), repo_targets, dbs)
            .map(Some)
    }

    fn aur_changes(
        &self,
        package: &str,
        record: Option<&AurRecord>,
        repo_targets: &[String],
        dbs: &PackageDbs,
    ) -> Result<RepoChanges, PlanError> {
        let looked_up;
        let record = if let Some(record) = record {
            record
        } else {
            looked_up = aur::info(&[package])
                .map_err(AurPlanError::from)?
                .into_iter()
                .next()
                .ok_or_else(|| AurPlanError::NotInAur(package.to_string()))?;
            &looked_up
        };
        let db_path = self.sync.db_path();
        let plan = aur::planned(record, dbs, db_path)?;
        let mut needed = repo_targets.to_vec();
        needed.extend(plan.repo_depends.iter().cloned());
        let mut everything = needed.clone();
        everything.extend(plan.repo_build_tools.iter().cloned());
        let printed = printed_unless_empty(db_path, &everything)?;
        let build_tools = if plan.repo_build_tools.is_empty() {
            HashSet::new()
        } else {
            names_only_in(&printed, &printed_unless_empty(db_path, &needed)?)
        };
        let behind = is_behind(&printed, |name| dbs.installed(name).is_some());
        let printed = if behind {
            pacman_print::printed(db_path, Transaction::UpdateAll { also: &everything })?
        } else {
            printed
        };
        Ok(RepoChanges {
            printed,
            behind,
            build_tools,
            aur: plan,
            ..RepoChanges::default()
        })
    }

    fn update_all_building(&self, aur: AurPlan) -> Result<RepoChanges, PlanError> {
        let updated_with = |also: &[String]| {
            pacman_print::printed(self.sync.db_path(), Transaction::UpdateAll { also })
        };
        let mut everything = aur.repo_depends.clone();
        everything.extend(aur.repo_build_tools.iter().cloned());
        let printed = updated_with(&everything)?;
        let build_tools = if aur.repo_build_tools.is_empty() {
            HashSet::new()
        } else {
            names_only_in(&printed, &updated_with(&aur.repo_depends)?)
        };
        Ok(RepoChanges {
            printed,
            build_tools,
            aur,
            ..RepoChanges::default()
        })
    }

    fn any_needs_restart<'row>(&self, mut rows: impl Iterator<Item = &'row PackageRow>) -> bool {
        rows.any(|row| self.restart.needs_restart(&row.name))
    }

    fn system_first(&self, rows: &[PackageRow]) -> Value {
        let updates: Vec<&PackageRow> = rows
            .iter()
            .filter(|row| row.reason == Reason::Update)
            .collect();
        json!({
            "count": updates.len(),
            "download": updates.iter().map(|row| row.download).sum::<u64>(),
            "restart": self.any_needs_restart(updates.iter().copied()),
        })
    }

    fn news_check(&mut self, dbs: &PackageDbs) -> NewsCheck {
        match self.news.items() {
            Ok(items) => NewsCheck {
                notes: news::relevant_notes(
                    items,
                    last_full_upgrade(),
                    |name| dbs.installed(name).is_some(),
                    &news::read_ids(),
                ),
                checked: true,
            },
            Err(error) => {
                log::info!("{error}");
                NewsCheck {
                    notes: Vec::new(),
                    checked: false,
                }
            }
        }
    }
}

fn named_past_holds(
    change: &Change,
    resolved: &[Printed],
    is_held: impl Fn(&str, &str) -> bool,
) -> Vec<String> {
    let mut named = change.targets().to_vec();
    named.extend(
        resolved
            .iter()
            .filter(|package| !change.is_target(&package.name))
            .filter(|package| is_held(package.name.as_str(), package.version.as_str()))
            .map(|package| package.name.clone()),
    );
    named
}

impl RepoChanges {
    fn builds(&self) -> Builds {
        if self.aur.builds.is_empty() {
            Builds::Nothing
        } else {
            Builds::FromAur
        }
    }

    fn is_target(&self, change: &Change, package: &str) -> bool {
        change.is_target(package) || self.named_past_holds.iter().any(|name| name == package)
    }

    fn shown_version_of(&self, package: &str) -> Option<&str> {
        self.printed
            .iter()
            .find(|printed| printed.name == package)
            .map(|printed| shown_version(&printed.version))
    }

    fn holds_ended(&self, change: &Change) -> Value {
        if !change.ends_holds() {
            return Value::Null;
        }
        let also: Vec<Value> = self
            .named_past_holds
            .iter()
            .filter(|name| !change.is_target(name))
            .map(|name| json!({"name": name, "version": self.shown_version_of(name)}))
            .collect();
        let version = change
            .targets()
            .first()
            .and_then(|target| self.shown_version_of(target));
        json!({"version": version, "also": also})
    }
}

fn is_behind(printed: &[Printed], is_installed: impl Fn(&str) -> bool) -> bool {
    printed.iter().any(|package| is_installed(&package.name))
}

fn names_only_in(printed: &[Printed], others: &[Printed]) -> HashSet<String> {
    let others: HashSet<&str> = others.iter().map(|package| package.name.as_str()).collect();
    printed
        .iter()
        .map(|package| package.name.as_str())
        .filter(|name| !others.contains(name))
        .map(String::from)
        .collect()
}

fn printed_unless_empty(db_path: &Path, packages: &[String]) -> Result<Vec<Printed>, PlanError> {
    if packages.is_empty() {
        return Ok(Vec::new());
    }
    Ok(pacman_print::printed(
        db_path,
        Transaction::Install(packages),
    )?)
}

fn free_bytes() -> Result<u64, PlanError> {
    let stat = rustix::fs::statvfs(SYSTEM_ROOT).map_err(PlanError::Space)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}
