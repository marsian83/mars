mod case_run;
mod cut;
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
use crate::fixtures;
use crate::fixtures::BuiltFixture;
use crate::matrix::Case;
use crate::matrix::CutCase;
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

pub(crate) enum Selected<'matrix> {
    Install(&'matrix Case),
    Cut {
        cut: &'matrix CutCase,
        case: &'matrix Case,
    },
    Graphics(&'matrix GraphicsCase),
}

impl Selected<'_> {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Install(case) => &case.name,
            Self::Cut { cut, .. } => &cut.name,
            Self::Graphics(graphics) => &graphics.name,
        }
    }

    pub(crate) fn tier(&self) -> u8 {
        match self {
            Self::Install(case) => case.tier,
            Self::Cut { cut, .. } => cut.tier,
            Self::Graphics(graphics) => graphics.tier,
        }
    }

    pub(crate) fn fixture(&self) -> &str {
        match self {
            Self::Install(case) | Self::Cut { case, .. } => &case.fixture,
            Self::Graphics(graphics) => &graphics.fixture,
        }
    }

    pub(crate) fn kind(&self) -> CaseKind {
        match self {
            Self::Install(_) => CaseKind::Install,
            Self::Cut { .. } => CaseKind::Cut,
            Self::Graphics(_) => CaseKind::Graphics,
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
    installs.chain(cuts).chain(graphics).collect()
}

pub(crate) fn run_selected(
    workspace: &Workspace,
    matrix: &Matrix,
    tier: u8,
    names: &[String],
) -> anyhow::Result<bool> {
    let all = everything(matrix)?;
    for name in names {
        if !all.iter().any(|selected| selected.name() == name) {
            anyhow::bail!("no case, cut or graphics run named {name}");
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
    for item in &selected {
        let report = run_one(workspace, matrix, &live, &out, item, &mut fixtures);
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

fn run_one(
    workspace: &Workspace,
    matrix: &Matrix,
    live: &LiveIso,
    out: &Path,
    item: &Selected<'_>,
    fixtures: &mut BTreeMap<String, BuiltFixture>,
) -> CaseReport {
    let logs = out.join(item.name());
    let mut timings = Timings::default();
    let result = built(workspace, matrix, live, item.fixture(), fixtures).and_then(|fixture| {
        let mut run = CaseRun::new(workspace, live, fixture, logs.clone())?;
        let verdict = run_item(&mut run, matrix, item);
        timings = mem::take(&mut run.timings);
        verdict
    });
    CaseReport {
        name: item.name().to_owned(),
        kind: item.kind(),
        outcome: Outcome::from_result(result),
        timings,
        logs,
    }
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
