use std::collections::HashSet;
use std::collections::VecDeque;
use std::path::Path;
use std::slice;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;

use mars_store_catalog::Catalog;
use mars_store_catalog::CatalogError;
use mars_store_catalog::Source;
use serde_json::Value;
use serde_json::json;
use thiserror::Error;

use super::news;
use super::news::ArchNews;
use super::pacman_print;
use super::pacman_print::PrintError;
use super::pacman_print::Printed;
use super::pacman_print::Transaction;
use super::private_sync::PrivateSync;
use super::private_sync::SyncError;
use crate::aur;
use crate::aur::AurPlan;
use crate::aur::AurPlanError;
use crate::aur::AurRecord;
use crate::aur::BuildTime;
use crate::aur::PinError;
use crate::aur::RpcError;
use crate::aur::Variant;
use crate::pacman::PackageDbs;
use crate::pacman::PackageDbsError;
use crate::pages::PACKAGE_ID_PREFIX;
use crate::restart_rule::RestartRule;

const SYSTEM_ROOT: &str = "/";
const UPDATE_ALL_TITLE: &str = "Update all";
const REPAIR_TITLE: &str = "Repair";
const REPO_SOURCE: &str = "repo";
const AUR_SOURCE: &str = "aur";
const PACNEW_NOT_COUNTED_YET: u32 = 0;
const KEPT_PLANS: usize = 8;

#[derive(Debug)]
pub(crate) struct Target {
    id: String,
    package: String,
    name: String,
    source: Source,
    aur: Option<AurRecord>,
}

#[derive(Debug)]
pub(crate) struct Packages {
    title: String,
    names: Vec<String>,
}

#[derive(Debug)]
pub(crate) enum Change {
    Install(Target),
    Remove(Target),
    InstallPackages(Packages),
    RemovePackages(Packages),
    UpdateAll,
    Repair,
}

#[derive(Debug, Error)]
pub(crate) enum AskError {
    #[error("a plan is for install, remove, packages, update_all or repair")]
    UnknownKind,
    #[error("installing or removing needs an app id")]
    NoTarget,
    #[error("a packages plan needs a title and package names to install or to remove")]
    NoPackages,
    #[error("the Store has no app {0}")]
    UnknownApp(String),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

#[derive(Debug, Error)]
pub(crate) enum PlanError {
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error(transparent)]
    Pacman(#[from] PrintError),
    #[error("reading pacman's databases: {0}")]
    Dbs(#[from] PackageDbsError),
    #[error("checking free space on {SYSTEM_ROOT}: {0}")]
    Space(rustix::io::Errno),
    #[error(transparent)]
    Aur(#[from] AurPlanError),
}

pub(crate) struct Planned {
    pub(crate) call: u64,
    pub(crate) plan: Result<Value, PlanError>,
}

pub(crate) struct Planner {
    asks: Sender<Ask>,
}

#[derive(Default)]
pub(crate) struct KeptPlans {
    plans: VecDeque<Value>,
}

struct Ask {
    call: u64,
    change: Change,
}

struct Planning {
    sync: PrivateSync,
    news: ArchNews,
    restart: RestartRule,
    made: u64,
}

#[derive(Default)]
struct RepoChanges {
    printed: Vec<Printed>,
    behind: bool,
    build_tools: HashSet<String>,
    aur: AurPlan,
}

#[derive(Default)]
struct AurParts {
    builds: Vec<Value>,
    first_time: Vec<Value>,
}

struct NewsCheck {
    notes: Vec<Value>,
    checked: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reason {
    Target,
    Dependency,
    BuildTool,
    Update,
}

struct PackageRow {
    name: String,
    source: &'static str,
    from: Option<String>,
    to: Option<String>,
    reason: Reason,
    download: u64,
    installed_delta: i64,
}

impl Change {
    pub(crate) fn asked(args: &Value, catalog: Option<&Catalog>) -> Result<Change, AskError> {
        let target = || {
            let id = args
                .get("id")
                .and_then(Value::as_str)
                .ok_or(AskError::NoTarget)?;
            Target::of(id, catalog)
        };
        match args.get("kind").and_then(Value::as_str) {
            Some("install") => Ok(Change::Install(target()?)),
            Some("remove") => Ok(Change::Remove(target()?)),
            Some("packages") => Packages::asked(args),
            Some("update_all") => Ok(Change::UpdateAll),
            Some("repair") => Ok(Change::Repair),
            _ => Err(AskError::UnknownKind),
        }
    }

    fn kind_name(&self) -> &'static str {
        match self {
            Change::Install(_) | Change::InstallPackages(_) => "install",
            Change::Remove(_) | Change::RemovePackages(_) => "remove",
            Change::UpdateAll => "update_all",
            Change::Repair => "repair",
        }
    }

    fn title(&self) -> &str {
        match self {
            Change::Install(target) | Change::Remove(target) => &target.name,
            Change::InstallPackages(packages) | Change::RemovePackages(packages) => &packages.title,
            Change::UpdateAll => UPDATE_ALL_TITLE,
            Change::Repair => REPAIR_TITLE,
        }
    }

    fn apps(&self) -> Vec<&str> {
        match self {
            Change::Install(target) | Change::Remove(target) => vec![target.id.as_str()],
            Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => Vec::new(),
        }
    }

    #[must_use]
    pub(crate) fn aur_install(&self) -> Option<&str> {
        match self {
            Change::Install(target) if target.source == Source::Aur => Some(&target.package),
            Change::Install(_)
            | Change::Remove(_)
            | Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => None,
        }
    }

    #[must_use]
    pub(crate) fn app_id(&self) -> &str {
        match self {
            Change::Install(target) | Change::Remove(target) => &target.id,
            Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => "",
        }
    }

    #[must_use]
    pub(crate) fn installing(self, pick: Variant) -> Change {
        match self {
            Change::Install(target) => Change::Install(Target {
                id: target.id,
                package: pick.package,
                name: target.name,
                source: pick.source,
                aur: pick.record,
            }),
            other => other,
        }
    }

    fn targets(&self) -> &[String] {
        match self {
            Change::Install(target) | Change::Remove(target) => slice::from_ref(&target.package),
            Change::InstallPackages(packages) | Change::RemovePackages(packages) => &packages.names,
            Change::UpdateAll | Change::Repair => &[],
        }
    }

    fn is_target(&self, package: &str) -> bool {
        self.targets().iter().any(|target| target == package)
    }

    fn removes(&self) -> bool {
        matches!(self, Change::Remove(_) | Change::RemovePackages(_))
    }
}

impl Packages {
    fn asked(args: &Value) -> Result<Change, AskError> {
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .ok_or(AskError::NoPackages)?;
        let names = |field: &str| -> Option<Vec<String>> {
            let names: Vec<String> = args
                .get(field)?
                .as_array()?
                .iter()
                .map(|name| {
                    name.as_str()
                        .filter(|name| !name.is_empty())
                        .map(String::from)
                })
                .collect::<Option<Vec<String>>>()?;
            (!names.is_empty()).then_some(names)
        };
        let packages = |listed| Packages {
            title: title.to_string(),
            names: listed,
        };
        match (names("install"), names("remove")) {
            (Some(install), None) => Ok(Change::InstallPackages(packages(install))),
            (None, Some(remove)) => Ok(Change::RemovePackages(packages(remove))),
            _ => Err(AskError::NoPackages),
        }
    }
}

impl Target {
    fn of(id: &str, catalog: Option<&Catalog>) -> Result<Target, AskError> {
        if let Some(package) = id.strip_prefix(PACKAGE_ID_PREFIX) {
            let in_aur = match catalog {
                Some(catalog) => catalog.find_aur(package)?.is_some(),
                None => false,
            };
            return Ok(Target {
                id: id.to_string(),
                package: package.to_string(),
                name: package.to_string(),
                source: if in_aur { Source::Aur } else { Source::Repo },
                aur: None,
            });
        }
        let unknown = || AskError::UnknownApp(id.to_string());
        let catalog = catalog.ok_or_else(unknown)?;
        let index = catalog.find_app(id)?.ok_or_else(unknown)?;
        let app = catalog.app(index)?;
        Ok(Target {
            id: id.to_string(),
            package: app.package.to_string(),
            name: app.name.to_string(),
            source: app.source,
            aur: None,
        })
    }
}

impl AskError {
    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            AskError::UnknownKind | AskError::NoTarget | AskError::NoPackages => "bad_request",
            AskError::UnknownApp(_) => "not_found",
            AskError::Catalog(_) => "failed",
        }
    }
}

impl PlanError {
    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            PlanError::Sync(SyncError::Offline)
            | PlanError::Aur(AurPlanError::Rpc(RpcError::Offline(_))) => "unavailable",
            PlanError::Sync(_) | PlanError::Aur(AurPlanError::Pin(PinError::Clone { .. })) => {
                "download_failed"
            }
            PlanError::Pacman(PrintError::Refused(_)) => "pacman_failed",
            PlanError::Aur(AurPlanError::NotInAur(_) | AurPlanError::Unresolvable { .. }) => {
                "not_found"
            }
            PlanError::Pacman(_) | PlanError::Dbs(_) | PlanError::Space(_) | PlanError::Aur(_) => {
                "failed"
            }
        }
    }

    #[must_use]
    pub(crate) fn message(&self) -> String {
        match self {
            PlanError::Sync(SyncError::Offline) => {
                "Can't work out the changes while offline.".to_string()
            }
            PlanError::Pacman(PrintError::Refused(said)) => {
                format!("Couldn't work out the changes: {said}")
            }
            other => format!("Couldn't work out the changes: {other}"),
        }
    }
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

    pub(crate) fn ask(&self, call: u64, change: Change) {
        self.asks
            .send(Ask { call, change })
            .expect("the plan thread runs until its Planner drops");
    }
}

impl KeptPlans {
    pub(crate) fn keep(&mut self, plan: Value) {
        if self.plans.len() == KEPT_PLANS {
            self.plans.pop_front();
        }
        self.plans.push_back(plan);
    }

    #[must_use]
    pub(crate) fn plan(&self, id: &str) -> Option<&Value> {
        self.plans.iter().find(|plan| plan["id"] == id)
    }
}

fn plan_until_dropped(asked: &Receiver<Ask>, planned: &impl Fn(Planned)) {
    let mut planning = Planning {
        sync: PrivateSync::in_cache(),
        news: ArchNews::default(),
        restart: RestartRule::of_running_kernel(),
        made: 0,
    };
    while let Ok(ask) = asked.recv() {
        let plan = planning.plan(&ask.change);
        planned(Planned {
            call: ask.call,
            plan,
        });
    }
}

impl Planning {
    fn plan(&mut self, change: &Change) -> Result<Value, PlanError> {
        if change.removes() {
            self.sync.linked_to_local()?;
        } else {
            self.sync.refreshed()?;
        }
        let dbs = PackageDbs::read(self.sync.db_path())?;
        let changes = self.repo_changes(change, &dbs)?;
        let mut rows: Vec<PackageRow> = changes
            .printed
            .iter()
            .map(|printed| package_row(printed, change, &changes.build_tools, &dbs))
            .collect();
        rows.extend(aur_rows(&changes.aur, change, &dbs));
        let download: u64 = rows.iter().map(|row| row.download).sum();
        let installed_delta: i64 = rows.iter().map(|row| row.installed_delta).sum();
        let free = free_bytes()?;
        let needed = download.saturating_add(installed_delta.max(0).unsigned_abs());
        let restart = !change.removes() && self.any_needs_restart(rows.iter());
        let system_first = changes.behind.then(|| self.system_first(&rows));
        let news = if changes.behind || matches!(change, Change::UpdateAll | Change::Repair) {
            self.news_check(&dbs)
        } else {
            NewsCheck {
                notes: Vec::new(),
                checked: true,
            }
        };
        let aur = AurParts::of(&changes.aur);
        self.made += 1;
        Ok(json!({
            "id": format!("plan-{}", self.made),
            "kind": change.kind_name(),
            "title": change.title(),
            "apps": change.apps(),
            "packages": rows.iter().map(PackageRow::to_json).collect::<Vec<Value>>(),
            "download": download,
            "installed_delta": installed_delta,
            "free": free,
            "enough_space": free >= needed,
            "restart": restart,
            "system_first": system_first,
            "aur": aur.builds,
            "first_aur": aur.first_time,
            "news": news.notes,
            "news_checked": news.checked,
            "pacnew": PACNEW_NOT_COUNTED_YET,
        }))
    }

    fn repo_changes(&self, change: &Change, dbs: &PackageDbs) -> Result<RepoChanges, PlanError> {
        let db_path = self.sync.db_path();
        let transaction = match change {
            Change::Install(target) if target.source == Source::Aur => {
                return self.aur_changes(target, dbs);
            }
            Change::Install(_) => Transaction::Install(change.targets()),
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
            Change::UpdateAll | Change::Repair => Transaction::UpdateAll { also: &[] },
        };
        let printed = pacman_print::printed(db_path, transaction)?;
        let installing = matches!(change, Change::Install(_));
        if !installing || !is_behind(&printed, |name| dbs.installed(name).is_some()) {
            return Ok(RepoChanges {
                printed,
                ..RepoChanges::default()
            });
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

    fn aur_changes(&self, target: &Target, dbs: &PackageDbs) -> Result<RepoChanges, PlanError> {
        let looked_up;
        let record = if let Some(record) = &target.aur {
            record
        } else {
            looked_up = aur::info(&[target.package.as_str()])
                .map_err(AurPlanError::from)?
                .into_iter()
                .next()
                .ok_or_else(|| AurPlanError::NotInAur(target.package.clone()))?;
            &looked_up
        };
        let db_path = self.sync.db_path();
        let plan = aur::planned(record, dbs, db_path)?;
        let mut everything = plan.repo_depends.clone();
        everything.extend(plan.repo_build_tools.iter().cloned());
        let printed = printed_unless_empty(db_path, &everything)?;
        let needed_after_build: HashSet<String> = if plan.repo_build_tools.is_empty() {
            HashSet::new()
        } else {
            printed_unless_empty(db_path, &plan.repo_depends)?
                .into_iter()
                .map(|package| package.name)
                .collect()
        };
        let build_tools = printed
            .iter()
            .map(|package| package.name.clone())
            .filter(|name| !plan.repo_build_tools.is_empty() && !needed_after_build.contains(name))
            .collect();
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
                    news::last_full_upgrade(),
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

fn is_behind(printed: &[Printed], is_installed: impl Fn(&str) -> bool) -> bool {
    printed.iter().any(|package| is_installed(&package.name))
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

fn aur_rows<'plan>(
    plan: &'plan AurPlan,
    change: &'plan Change,
    dbs: &'plan PackageDbs,
) -> impl Iterator<Item = PackageRow> + 'plan {
    plan.builds.iter().map(move |build| PackageRow {
        name: build.package.clone(),
        source: AUR_SOURCE,
        from: dbs
            .installed(&build.package)
            .map(|package| package.version.to_string()),
        to: Some(build.version.clone()),
        reason: row_reason(change.is_target(&build.package), false),
        download: 0,
        installed_delta: 0,
    })
}

fn package_row(
    printed: &Printed,
    change: &Change,
    build_tools: &HashSet<String>,
    dbs: &PackageDbs,
) -> PackageRow {
    let installed = dbs.installed(&printed.name);
    let installed_size = installed.map_or(0, |package| signed_bytes(package.installed_size));
    let reason = match row_reason(change.is_target(&printed.name), installed.is_some()) {
        Reason::Dependency if build_tools.contains(&printed.name) => Reason::BuildTool,
        other => other,
    };
    if change.removes() {
        return PackageRow {
            name: printed.name.clone(),
            source: REPO_SOURCE,
            from: Some(printed.version.clone()),
            to: None,
            reason,
            download: 0,
            installed_delta: installed_size.saturating_neg(),
        };
    }
    let new_size = dbs
        .available(&printed.name)
        .map_or(0, |package| signed_bytes(package.installed_size));
    PackageRow {
        name: printed.name.clone(),
        source: REPO_SOURCE,
        from: installed.map(|package| package.version.to_string()),
        to: Some(printed.version.clone()),
        reason,
        download: printed.download,
        installed_delta: new_size.saturating_sub(installed_size),
    }
}

fn row_reason(is_target: bool, is_installed: bool) -> Reason {
    match (is_target, is_installed) {
        (true, _) => Reason::Target,
        (false, true) => Reason::Update,
        (false, false) => Reason::Dependency,
    }
}

fn free_bytes() -> Result<u64, PlanError> {
    let stat = rustix::fs::statvfs(SYSTEM_ROOT).map_err(PlanError::Space)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

fn signed_bytes(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

impl Reason {
    fn name(self) -> &'static str {
        match self {
            Reason::Target => "target",
            Reason::Dependency => "dependency",
            Reason::BuildTool => "build_tool",
            Reason::Update => "update",
        }
    }
}

impl AurParts {
    fn of(plan: &AurPlan) -> AurParts {
        let builds = plan
            .builds
            .iter()
            .map(|build| {
                json!({
                    "package": build.package,
                    "base": build.base,
                    "maintainer": build.maintainer,
                    "commit": build.commit,
                    "builds": build.time != BuildTime::ReadyMade,
                    "minutes": build.time.minutes(),
                })
            })
            .collect();
        let first_time = plan
            .builds
            .iter()
            .filter(|build| build.first_time)
            .map(|build| json!({"package": build.package, "maintainer": build.maintainer}))
            .collect();
        AurParts { builds, first_time }
    }
}

impl PackageRow {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "from": self.from,
            "to": self.to,
            "source": self.source,
            "reason": self.reason.name(),
            "download": self.download,
            "installed_delta": self.installed_delta,
        })
    }
}

#[cfg(test)]
mod tests;
