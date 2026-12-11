mod case_run;
mod cut;
mod firmware_boot;
mod graphics;
mod install;
mod installed_boot;
mod plan_request;
mod refusals;
mod written_disk;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fs;
use std::mem;
use std::path::Path;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use anyhow::Context;

use self::case_run::CaseRun;
use crate::cli::KeepDisks;
use crate::fixtures;
use crate::fixtures::BuiltFixture;
use crate::matrix::Case;
use crate::matrix::CutCase;
use crate::matrix::FirmwareBoot;
use crate::matrix::GraphicsCase;
use crate::matrix::Matrix;
use crate::qemu::LiveIso;
use crate::report;
use crate::report::CaseKind;
use crate::report::CaseReport;
use crate::report::Outcome;
use crate::report::Timings;
use crate::report::Verdict;
use crate::workspace::Workspace;

const GIB: u64 = 1024 * 1024 * 1024;
const ROOM_FOR_A_CASE: u64 = 16 * GIB;

pub(crate) enum Selected<'matrix> {
    Install(&'matrix Case),
    Cut {
        cut: &'matrix CutCase,
        case: &'matrix Case,
    },
    Graphics(&'matrix GraphicsCase),
    FirmwareBoot(&'matrix FirmwareBoot),
}

impl Selected<'_> {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Install(case) => &case.name,
            Self::Cut { cut, .. } => &cut.name,
            Self::Graphics(graphics) => &graphics.name,
            Self::FirmwareBoot(boot) => &boot.name,
        }
    }

    pub(crate) fn tier(&self) -> u8 {
        match self {
            Self::Install(case) => case.tier,
            Self::Cut { cut, .. } => cut.tier,
            Self::Graphics(graphics) => graphics.tier,
            Self::FirmwareBoot(boot) => boot.tier,
        }
    }

    pub(crate) fn fixture(&self) -> &str {
        match self {
            Self::Install(case) | Self::Cut { case, .. } => &case.fixture,
            Self::Graphics(graphics) => &graphics.fixture,
            Self::FirmwareBoot(boot) => &boot.fixture,
        }
    }

    pub(crate) fn kind(&self) -> CaseKind {
        match self {
            Self::Install(_) => CaseKind::Install,
            Self::Cut { .. } => CaseKind::Cut,
            Self::Graphics(_) => CaseKind::Graphics,
            Self::FirmwareBoot(_) => CaseKind::FirmwareBoot,
        }
    }
}

pub(crate) fn everything(matrix: &Matrix) -> anyhow::Result<Vec<Selected<'_>>> {
    let installs = matrix.cases.iter().map(|case| Ok(Selected::Install(case)));
    let cuts = matrix.cuts.iter().map(|cut| {
        let case = matrix
            .case(&cut.case)
            .with_context(|| format!("cut {} names no case {}", cut.name, cut.case))?;
        Ok(Selected::Cut { cut, case })
    });
    let graphics = matrix
        .graphics
        .iter()
        .map(|graphics| Ok(Selected::Graphics(graphics)));
    let firmware_boots = matrix
        .firmware_boots
        .iter()
        .map(|boot| Ok(Selected::FirmwareBoot(boot)));
    installs
        .chain(cuts)
        .chain(graphics)
        .chain(firmware_boots)
        .collect()
}

pub(crate) fn run_selected(
    workspace: &Workspace,
    matrix: &Matrix,
    tier: u8,
    keep: KeepDisks,
    names: &[String],
) -> anyhow::Result<bool> {
    let all = everything(matrix)?;
    for name in names {
        if !all.iter().any(|selected| selected.name() == name) {
            anyhow::bail!("no case, cut, graphics or firmware run named {name}");
        }
    }
    let selected: Vec<Selected<'_>> = all
        .into_iter()
        .filter(|selected| {
            if names.is_empty() {
                selected.tier() <= tier
            } else {
                names.iter().any(|name| name == selected.name())
            }
        })
        .collect();
    let live = LiveIso::prepare(workspace)?;
    let out = workspace.out.join(run_name());
    fs::create_dir_all(&out)?;
    report::say(&format!(
        "{} runs, logs in {}",
        selected.len(),
        out.display()
    ))?;
    let mut fixtures = BTreeMap::new();
    let mut reports = Vec::new();
    let place = Place {
        workspace,
        matrix,
        live: &live,
        out: &out,
        keep,
    };
    for item in &selected {
        let report = run_one(&place, item, &mut fixtures);
        report::say(&report.summary())?;
        reports.push(report);
        report::write(&out, &reports)?;
    }
    Ok(reports
        .iter()
        .all(|report| report.outcome.counts_as_passed()))
}

pub(crate) fn build_fixtures(
    workspace: &Workspace,
    matrix: &Matrix,
    names: &[String],
) -> anyhow::Result<()> {
    let live = LiveIso::prepare(workspace)?;
    let wanted: Vec<&String> = if names.is_empty() {
        matrix.fixtures.keys().collect()
    } else {
        names.iter().collect()
    };
    for name in wanted {
        let built = fixtures::ensure(workspace, &live, name, matrix.fixture(name)?)?;
        report::say(&format!("{name}: {}", built.dir.display()))?;
    }
    Ok(())
}

struct Place<'run> {
    workspace: &'run Workspace,
    matrix: &'run Matrix,
    live: &'run LiveIso,
    out: &'run Path,
    keep: KeepDisks,
}

fn run_one(
    place: &Place<'_>,
    item: &Selected<'_>,
    fixtures: &mut BTreeMap<String, BuiltFixture>,
) -> CaseReport {
    let logs = place.out.join(item.name());
    let mut timings = Timings::default();
    let fixture = room_for_a_case(place.out).and_then(|()| {
        built(
            place.workspace,
            place.matrix,
            place.live,
            item.fixture(),
            fixtures,
        )
    });
    let outcome = match fixture {
        Ok(fixture) => run_on(place, fixture, &logs, item, &mut timings),
        Err(error) => Outcome::from_result(Err(error)),
    };
    CaseReport {
        name: item.name().to_owned(),
        kind: item.kind(),
        outcome,
        timings,
        logs,
    }
}

fn room_for_a_case(out: &Path) -> anyhow::Result<()> {
    let stats = rustix::fs::statvfs(out)
        .with_context(|| format!("couldn't read the free space in {}", out.display()))?;
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    if free < ROOM_FOR_A_CASE {
        anyhow::bail!(
            "{} has {} GiB free and a case may write {} GiB: QEMU pauses a machine whose disk can't grow, so the case would hang",
            out.display(),
            free / GIB,
            ROOM_FOR_A_CASE / GIB
        );
    }
    Ok(())
}

fn run_on(
    place: &Place<'_>,
    fixture: &BuiltFixture,
    logs: &Path,
    item: &Selected<'_>,
    timings: &mut Timings,
) -> Outcome {
    let mut run = match CaseRun::new(place.workspace, place.live, fixture, logs.to_owned()) {
        Ok(run) => run,
        Err(error) => return Outcome::from_result(Err(error)),
    };
    let outcome = Outcome::from_result(run_item(&mut run, place.matrix, item));
    *timings = mem::take(&mut run.timings);
    if place.keep == KeepDisks::OnFailure
        && outcome.counts_as_passed()
        && let Err(error) = run.discard_disks()
    {
        return Outcome::from_result(Err(error));
    }
    outcome
}

fn run_item(
    run: &mut CaseRun<'_>,
    matrix: &Matrix,
    item: &Selected<'_>,
) -> anyhow::Result<Verdict> {
    match item {
        Selected::Install(case) => {
            install::run(run, case, &matrix.answers_for(case)).map(Verdict::Checked)
        }
        Selected::Cut { cut, case } => {
            cut::run(run, cut, case, &matrix.answers_for(case)).map(Verdict::Checked)
        }
        Selected::Graphics(graphics) => graphics::run(run, graphics),
        Selected::FirmwareBoot(boot) => firmware_boot::run(run, boot),
    }
}

fn built<'cache>(
    workspace: &Workspace,
    matrix: &Matrix,
    live: &LiveIso,
    name: &str,
    fixtures: &'cache mut BTreeMap<String, BuiltFixture>,
) -> anyhow::Result<&'cache BuiltFixture> {
    match fixtures.entry(name.to_owned()) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => {
            let fixture = fixtures::ensure(workspace, live, name, matrix.fixture(name)?)?;
            Ok(entry.insert(fixture))
        }
    }
}

fn run_name() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    format!("run-{seconds}")
}
