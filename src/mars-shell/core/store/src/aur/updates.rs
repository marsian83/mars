use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic;
use std::sync::atomic::AtomicUsize;
use std::thread;

use mars_pacman::vercmp;
use thiserror::Error;

use super::builds::AurPlan;
use super::builds::AurPlanError;
use super::builds::planned_together;
use super::built_records::BuiltRecords;
use super::pinned::PinError;
use super::pinned::Pinned;
use super::repository::RepositoryError;
use super::rpc;
use super::rpc::AurRecord;
use super::rpc::RpcError;
use super::srcinfo;
use crate::pacman::PackageDbs;
use comparison::BuiltHere;
use comparison::Origin;

mod also_built;
mod build_script;
mod choice;
mod comparison;
mod file_changes;
mod merged_plan;
mod script_change;
mod shown_text;
mod snapshot;

pub(crate) use also_built::AlsoBuilt;
pub(crate) use choice::LeftOutToo;
pub(crate) use choice::choice;
pub(crate) use merged_plan::AskedBuild;
pub(crate) use merged_plan::build_arguments;
pub(crate) use merged_plan::helper_arguments;
pub(crate) use merged_plan::merged;
pub(crate) use merged_plan::update_built_arguments;
pub(crate) use script_change::ScriptChange;
pub(crate) use shown_text::shown;

const READ_AT_ONCE: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Newer {
    pub(crate) package: String,
    pub(crate) base: String,
    pub(crate) to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AurUpdate {
    pub(crate) base: String,
    pub(crate) packages: Vec<String>,
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) maintainer: Option<String>,
    pub(crate) commit: String,
    pub(crate) change: ScriptChange,
    pub(crate) files: Vec<FileChange>,
    pub(crate) plan: AurPlan,
    pub(crate) also_builds: Vec<AlsoBuilt>,
}

pub(crate) struct NewerRecords(Vec<AurRecord>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileChange {
    pub(crate) name: String,
    pub(crate) lines: Vec<String>,
    pub(crate) cut: usize,
    pub(crate) state: FileState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileState {
    Added,
    Changed,
    Removed,
    Whole,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AurWaiting {
    pub(crate) updates: Vec<AurUpdate>,
    pub(crate) unread: Vec<String>,
}

#[derive(Debug, Error)]
enum UnreadError {
    #[error(transparent)]
    Pin(#[from] PinError),
    #[error(transparent)]
    Plan(#[from] AurPlanError),
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    #[error("its repository says {0:?}, which is no newer version")]
    NotNewer(String),
    #[error("it changed while it was being read")]
    Moved,
}

struct BaseUpdate<'a> {
    base: &'a str,
    records: Vec<&'a AurRecord>,
}

pub(crate) fn waiting(dbs: &PackageDbs, db_path: &Path) -> Result<AurWaiting, RpcError> {
    Ok(compared(&newer(dbs)?, dbs, db_path))
}

pub(crate) fn newer(dbs: &PackageDbs) -> Result<NewerRecords, RpcError> {
    let foreign: Vec<&str> = dbs
        .all_installed()
        .map(|package| package.name)
        .filter(|name| dbs.checks_aur(name))
        .collect();
    let mut records = rpc::info(&foreign)?;
    records.retain(|record| dbs.takes_from_aur(&record.name, &record.version));
    records.sort_by(|left, right| left.name.cmp(&right.name));
    records.dedup_by(|later, earlier| later.name == earlier.name);
    Ok(NewerRecords(records))
}

#[must_use]
pub(crate) fn compared(newer: &NewerRecords, dbs: &PackageDbs, db_path: &Path) -> AurWaiting {
    let built = BuiltRecords::read();
    let mut waiting = AurWaiting::default();
    let bases = by_base(&newer.0);
    let fetched = read_at_once(&bases, |base| base.fetched_if_outdated(dbs));
    let mut current = Vec::new();
    for (base, fetched) in bases.into_iter().zip(fetched) {
        match fetched {
            Ok(()) => current.push(base),
            Err(error) => waiting.leave_unread(base.base, base.packages(), &error),
        }
    }
    let read = read_at_once(&current, |base| base.read(dbs, db_path, &built));
    let mut commits = HashMap::new();
    let mut updates = Vec::new();
    for (base, update) in current.iter().zip(read) {
        match update.and_then(|update| agreeing(update, &mut commits)) {
            Ok(update) => updates.push(update),
            Err(error) => waiting.leave_unread(base.base, base.packages(), &error),
        }
    }
    let beside: Vec<Result<Vec<AlsoBuilt>, UnreadError>> = updates
        .iter()
        .map(|update| also_built::read_beside(update, &updates, dbs))
        .collect();
    for (update, beside) in updates.into_iter().zip(beside) {
        match beside {
            Ok(also_builds) => waiting.updates.push(AurUpdate {
                also_builds,
                ..update
            }),
            Err(error) => waiting.leave_unread(&update.base, update.packages, &error),
        }
    }
    waiting.unread.sort();
    waiting
}

impl NewerRecords {
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub(crate) fn listed(&self) -> Vec<Newer> {
        self.0
            .iter()
            .map(|record| Newer {
                package: record.name.clone(),
                base: record.base.clone(),
                to: shown(record.version.as_bytes()),
            })
            .collect()
    }
}

impl AurWaiting {
    fn leave_unread(&mut self, base: &str, packages: Vec<String>, error: &UnreadError) {
        log::warn!("reading the AUR update of {base}: {error}");
        self.unread.extend(packages);
    }
}

fn by_base(records: &[AurRecord]) -> Vec<BaseUpdate<'_>> {
    let mut bases: BTreeMap<&str, Vec<&AurRecord>> = BTreeMap::new();
    for record in records {
        bases.entry(&record.base).or_default().push(record);
    }
    bases
        .into_iter()
        .map(|(base, records)| BaseUpdate { base, records })
        .collect()
}

fn read_at_once<T: Send>(
    bases: &[BaseUpdate<'_>],
    read: impl Fn(&BaseUpdate<'_>) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let read_the_rest = || {
        let mut answers = Vec::new();
        loop {
            let index = next.fetch_add(1, atomic::Ordering::Relaxed);
            let Some(base) = bases.get(index) else {
                return answers;
            };
            answers.push((index, read(base)));
        }
    };
    let mut answers: Vec<(usize, T)> = thread::scope(|scope| {
        let readers: Vec<_> = (0..READ_AT_ONCE.min(bases.len()))
            .map(|_| scope.spawn(read_the_rest))
            .collect();
        readers
            .into_iter()
            .flat_map(|reader| reader.join().expect("reading a base never panics"))
            .collect()
    });
    answers.sort_by_key(|(index, _)| *index);
    answers.into_iter().map(|(_, answer)| answer).collect()
}

fn agreeing(
    update: AurUpdate,
    commits: &mut HashMap<String, String>,
) -> Result<AurUpdate, UnreadError> {
    if agrees_with(&update.plan, commits) {
        Ok(update)
    } else {
        Err(UnreadError::Moved)
    }
}

fn agrees_with(plan: &AurPlan, commits: &mut HashMap<String, String>) -> bool {
    plan.builds.iter().all(|build| {
        let commit = commits
            .entry(build.base.clone())
            .or_insert_with(|| build.commit.clone());
        *commit == build.commit
    })
}

impl BaseUpdate<'_> {
    fn packages(&self) -> Vec<String> {
        self.records
            .iter()
            .map(|record| record.name.clone())
            .collect()
    }

    fn read(
        &self,
        dbs: &PackageDbs,
        db_path: &Path,
        built: &BuiltRecords,
    ) -> Result<AurUpdate, UnreadError> {
        let plan = planned_together(&self.records, dbs, db_path)?;
        let pinned = Pinned::fetched(self.base)?;
        let own_builds = || plan.builds.iter().filter(|build| build.base == self.base);
        let first = own_builds().next().ok_or(UnreadError::Moved)?;
        if own_builds().any(|build| build.commit != pinned.commit) {
            return Err(UnreadError::Moved);
        }
        let origins = self.origins(dbs, built);
        let installed = origins.as_deref().map(|origins| BuiltHere {
            base: self.base,
            origins,
        });
        let comparison = comparison::compared(pinned.repository(), &pinned.commit, installed)?;
        let versions = self.installed_versions(dbs);
        Ok(AurUpdate {
            base: self.base.to_string(),
            packages: self.packages(),
            from: versions.first().copied().unwrap_or_default().to_string(),
            to: shown(first.version.as_bytes()),
            maintainer: self.records[0]
                .maintainer
                .as_ref()
                .map(|name| shown(name.as_bytes())),
            commit: pinned.commit,
            change: comparison.change,
            files: comparison.files,
            plan,
            also_builds: Vec::new(),
        })
    }

    fn fetched_if_outdated(&self, dbs: &PackageDbs) -> Result<(), UnreadError> {
        let pinned = Pinned::fetched(self.base)?;
        if self.is_newer(&written_version(&pinned)?, dbs) {
            return Ok(());
        }
        let outdated = pinned.commit.clone();
        drop(pinned);
        let version = written_version(&Pinned::fetched_past(self.base, &outdated)?)?;
        if self.is_newer(&version, dbs) {
            Ok(())
        } else {
            Err(UnreadError::NotNewer(version))
        }
    }

    fn is_newer(&self, version: &str, dbs: &PackageDbs) -> bool {
        self.installed_versions(dbs)
            .iter()
            .all(|installed| vercmp(version, installed) == Ordering::Greater)
    }

    fn installed_versions<'db>(&self, dbs: &'db PackageDbs) -> Vec<&'db str> {
        self.records
            .iter()
            .filter_map(|record| dbs.installed(&record.name))
            .map(|installed| installed.version)
            .collect()
    }

    fn origins<'a>(&self, dbs: &'a PackageDbs, built: &'a BuiltRecords) -> Option<Vec<Origin<'a>>> {
        self.records
            .iter()
            .map(|record| {
                let installed = dbs.installed(&record.name)?;
                if installed.base != self.base || installed.signed {
                    return None;
                }
                if let Some(commit) = built.commit_of(&installed) {
                    return Some(Origin::Commit(commit));
                }
                let was_in_the_aur = record.first_submitted? < installed.build_date?;
                was_in_the_aur.then_some(Origin::Version(installed.version))
            })
            .collect()
    }
}

fn written_version(pinned: &Pinned) -> Result<String, RepositoryError> {
    let source_info = pinned.repository().source_info(&pinned.commit)?;
    Ok(srcinfo::version_of(&source_info))
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;
    use crate::aur::builds::BuildTime;
    use crate::aur::builds::PlannedBuild;

    fn plan(builds: &[(&str, &str)]) -> AurPlan {
        AurPlan {
            builds: builds
                .iter()
                .map(|&(base, commit)| PlannedBuild {
                    package: base.to_string(),
                    base: base.to_string(),
                    version: "1.0-1".to_string(),
                    maintainer: None,
                    commit: commit.to_string(),
                    time: BuildTime::ReadyMade,
                    first_time: false,
                })
                .collect(),
            ..AurPlan::default()
        }
    }

    fn origins(first_submitted: Option<u64>, built: &str) -> Option<String> {
        let desc = "%NAME%\ntool\n\n%VERSION%\n1.0-1\n\n%BASE%\ntool\n\n%BUILDDATE%\n2000\n\n";
        let dbs = PackageDbs::of_descs(&[("tool", desc)], &[]);
        let record = AurRecord {
            name: "tool".to_string(),
            base: "tool".to_string(),
            version: "1.1-1".to_string(),
            url: String::new(),
            maintainer: None,
            out_of_date: false,
            votes: 0,
            first_submitted,
            last_modified: None,
            provides: Vec::new(),
            build_tools: Vec::new(),
        };
        let bases = by_base(slice::from_ref(&record));
        let built = BuiltRecords::parsed(built);
        let origins = bases[0].origins(&dbs, &built)?;
        assert_eq!(origins.len(), 1);
        Some(match origins[0] {
            Origin::Commit(commit) => format!("commit {commit}"),
            Origin::Version(version) => format!("version {version}"),
        })
    }

    #[test]
    fn a_version_tells_what_was_built_only_when_the_aur_had_the_package_by_then() {
        assert_eq!(origins(Some(1999), "").as_deref(), Some("version 1.0-1"));
        assert_eq!(origins(Some(2000), ""), None);
        assert_eq!(origins(Some(3000), ""), None);
        assert_eq!(origins(None, ""), None);
    }

    #[test]
    fn a_record_of_the_installed_build_tells_its_commit_and_a_stale_one_nothing() {
        let recorded = "tool 1.0-1 2000 tool abc\n";
        assert_eq!(origins(Some(3000), recorded).as_deref(), Some("commit abc"));
        let rebuilt = "tool 1.0-1 1500 tool abc\n";
        assert_eq!(
            origins(Some(1000), rebuilt).as_deref(),
            Some("version 1.0-1")
        );
        assert_eq!(origins(Some(3000), rebuilt), None);
    }

    #[test]
    fn plans_that_pin_one_base_at_two_commits_disagree() {
        let mut commits = HashMap::new();
        assert!(agrees_with(
            &plan(&[("lib", "a"), ("app", "b")]),
            &mut commits
        ));
        assert!(agrees_with(&plan(&[("lib", "a")]), &mut commits));
        assert!(!agrees_with(&plan(&[("lib", "c")]), &mut commits));
    }
}
