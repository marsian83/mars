use std::cmp::Reverse;
use std::fs;
use std::ops::Range;
use std::ops::RangeBounds;
use std::path::Path;

use serde_json::{Value, json};

use super::blocked::{self, Blocked};
use super::changes_summary::{Naming, changes_summary, named_summary};
use super::history_file::{HistoryFile, Point, PointKind};
use super::places::Places;
use crate::util::desktop;

const PKGBASE: &str = "pkgbase";
const REDOES_WITHOUT_TO: usize = 1;

fn point_summary(point: &Point, naming: &Naming) -> String {
    match point.kind {
        PointKind::Install | PointKind::Remove => named_summary(&point.changes, naming),
        PointKind::Update | PointKind::Undid => changes_summary(&point.changes, naming),
    }
}

#[must_use]
pub(super) fn unread() -> Value {
    json!({"updated": null, "points": [], "undoing": null, "blocked": null})
}

#[must_use]
pub(super) fn read_now(places: &Places) -> Value {
    let history = HistoryFile::read(&places.boot_state());
    let blocked = blocked::blocked(places, history.updated);
    let kernels = kernel_packages(&places.kernel_modules());
    let running_kernel = fs::read_to_string(places.kernel_release())
        .ok()
        .map(|release| release.trim().to_string());
    let apps = desktop::installed_apps();
    let app_name = |package: &str| apps.app_for(package).map(|app| app.name);
    let naming = Naming {
        kernels: &kernels,
        app_name: &app_name,
    };
    published(&history, blocked, running_kernel.as_deref(), &naming)
}

#[must_use]
pub(super) fn published(
    history: &HistoryFile,
    blocked: Option<Blocked>,
    running_kernel: Option<&str>,
    naming: &Naming,
) -> Value {
    let mut points: Vec<&Point> = history.points.iter().collect();
    points.sort_by_key(|point| Reverse(point.n));
    let shown = live(&points, ..);
    let rows: Vec<Value> = shown
        .iter()
        .map(|point| row(point, &points, &shown, running_kernel, naming))
        .collect();
    json!({
        "updated": history.updated,
        "points": rows,
        "undoing": history.undoing,
        "blocked": blocked,
    })
}

fn row(
    point: &Point,
    points: &[&Point],
    shown: &[&Point],
    running_kernel: Option<&str>,
    naming: &Naming,
) -> Value {
    let mut row = json!({
        "n": point.n,
        "when": point.when,
        "kind": point.kind,
        "changes_summary": point_summary(point, naming),
        "kernel_changes": kernel_changes(point, running_kernel),
    });
    match point.kind {
        PointKind::Undid => row["redoes"] = json!(redoes(point, points)),
        PointKind::Update | PointKind::Install | PointKind::Remove => {
            row["undoes"] = json!(undoes(point, shown));
        }
    }
    row
}

fn kernel_changes(point: &Point, running_kernel: Option<&str>) -> bool {
    match (point.kernel.as_deref(), running_kernel) {
        (Some(kernel), Some(running)) => kernel != running,
        _ => false,
    }
}

fn undoes(point: &Point, shown: &[&Point]) -> usize {
    shown
        .iter()
        .filter(|later| later.kind != PointKind::Undid && later.n >= point.n)
        .count()
}

fn redoes(undid: &Point, points: &[&Point]) -> usize {
    let Some(reverted) = reverted_range(undid) else {
        return REDOES_WITHOUT_TO;
    };
    live(points, ..undid.n)
        .iter()
        .filter(|point| point.kind != PointKind::Undid && reverted.contains(&point.n))
        .count()
}

fn live<'history, R: RangeBounds<u64>>(
    newest_first: &[&'history Point],
    among: R,
) -> Vec<&'history Point> {
    let mut live = Vec::new();
    let mut reverted: Vec<Range<u64>> = Vec::new();
    for &point in newest_first {
        if !among.contains(&point.n) || reverted.iter().any(|range| range.contains(&point.n)) {
            continue;
        }
        live.push(point);
        reverted.extend(reverted_range(point));
    }
    live
}

fn reverted_range(point: &Point) -> Option<Range<u64>> {
    match point.kind {
        PointKind::Undid => point.to.map(|to| to..point.n),
        PointKind::Update | PointKind::Install | PointKind::Remove => None,
    }
}

fn kernel_packages(modules: &Path) -> Vec<String> {
    let Ok(releases) = fs::read_dir(modules) else {
        return Vec::new();
    };
    releases
        .filter_map(Result::ok)
        .filter_map(|release| fs::read_to_string(release.path().join(PKGBASE)).ok())
        .map(|pkgbase| pkgbase.trim().to_string())
        .collect()
}
