use serde_json::Value;
use serde_json::json;

use super::super::pacman_print::Printed;
use super::RepoChanges;
use super::change::Change;
use crate::aur::AurPlan;
use crate::aur::BuildTime;
use crate::pacman::PackageDbs;

const REPO_SOURCE: &str = "repo";
const AUR_SOURCE: &str = "aur";

#[derive(Default)]
pub(super) struct AurParts {
    pub(super) builds: Vec<Value>,
    pub(super) first_time: Vec<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Reason {
    Target,
    Dependency,
    BuildTool,
    Update,
}

pub(super) struct PackageRow {
    pub(super) name: String,
    pub(super) source: &'static str,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) reason: Reason,
    pub(super) download: u64,
    pub(super) installed_delta: i64,
}

pub(super) fn aur_rows<'plan>(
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

pub(super) fn package_row(
    printed: &Printed,
    change: &Change,
    changes: &RepoChanges,
    dbs: &PackageDbs,
) -> PackageRow {
    let installed = dbs.installed(&printed.name);
    let installed_size = installed.map_or(0, |package| signed_bytes(package.installed_size));
    let is_target = changes.is_target(change, &printed.name);
    let reason = match row_reason(is_target, installed.is_some()) {
        Reason::Dependency if changes.build_tools.contains(&printed.name) => Reason::BuildTool,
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

pub(super) fn row_reason(is_target: bool, is_installed: bool) -> Reason {
    match (is_target, is_installed) {
        (true, _) => Reason::Target,
        (false, true) => Reason::Update,
        (false, false) => Reason::Dependency,
    }
}

fn signed_bytes(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

impl Reason {
    pub(super) fn name(self) -> &'static str {
        match self {
            Reason::Target => "target",
            Reason::Dependency => "dependency",
            Reason::BuildTool => "build_tool",
            Reason::Update => "update",
        }
    }
}

impl AurParts {
    pub(super) fn of(plan: &AurPlan) -> AurParts {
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
    pub(super) fn to_json(&self) -> Value {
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
