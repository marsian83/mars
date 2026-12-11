use std::time::Duration;

use anyhow::Context;
use mars_install_proto::Phase;
use mars_install_proto::PlanBody;
use mars_install_proto::PlanKind;
use mars_install_proto::Request;
use mars_install_proto::Step;
use mars_install_proto::StepStatus;
use mars_install_proto::UnfinishedAction;
use serde_json::Value;

use super::case_run::CaseRun;
use super::case_run::LiveSession;
use super::case_run::Scan;
use super::install::INSTALL_LIMIT;
use super::install::installed;
use super::installed_boot::CHECKS_DONE_MARK;
use super::installed_boot::PROMPT_MARK;
use super::installed_boot::Unlock;
use super::installed_boot::boot_and_check;
use super::plan_request;
use super::plan_request::PlanAnswer;
use super::plan_request::RequestedPlan;
use super::written_disk;
use super::written_disk::Written;
use crate::engine::Autopilot;
use crate::engine::EngineSession;
use crate::engine::Stop;
use crate::findings::Findings;
use crate::guest::Agent;
use crate::guest::Allowances;
use crate::guest::BootVariables;
use crate::guest::DiskRequest;
use crate::guest::FileCheck;
use crate::guest::Shrunk;
use crate::guest::Snapshot;
use crate::guest::compare_boot_entries;
use crate::guest::kept_partitions;
use crate::guest::no_new_partitions;
use crate::guest::standin_marker;
use crate::matrix::BootsAfterCut;
use crate::matrix::Case;
use crate::matrix::CutCase;
use crate::matrix::CutPoint;
use crate::matrix::ExpectedInstall;
use crate::matrix::FirmwareOutcome;

const HOOK_TOOL: &str = "/usr/lib/mars-vmtest/hook";
const HOOK_POLL_LIMIT: Duration = Duration::from_secs(30);
const SETTLE_WAIT: Duration = Duration::from_mins(10);
const AFTER_CUT_WAIT: Duration = Duration::from_mins(3);
const QUIET_WAIT: Duration = Duration::from_secs(90);
const PERCENT: u64 = 100;

pub(crate) fn run(
    run: &mut CaseRun<'_>,
    cut: &CutCase,
    case: &Case,
    answers: &[Value],
) -> anyhow::Result<Findings> {
    let mut findings = Findings::default();
    let wanted = case
        .plan
        .as_ref()
        .context("a cut needs a case that installs")?;
    let mut live = run.open_live(&case.machine, &case.prepare)?;
    let scanned = live.scan(if case.prepare.is_empty() {
        Scan::AsBooted
    } else {
        Scan::Fresh
    })?;
    let PlanAnswer::Offered(requested) =
        plan_request::request(&mut live.engine, &scanned, wanted, &live.paths)?
    else {
        anyhow::bail!("the engine refused the plan case {} makes", case.name);
    };
    if let Some(line) = cut.at.hook_line() {
        live.agent
            .output(&format!("{HOOK_TOOL} arm '{line}'"), HOOK_POLL_LIMIT)?;
    }
    let stop = drive_to_cut(&mut live, &cut.at, answers, case.bitlocker_tick)?;
    if let Some(ended) = ended_early(stop, cut) {
        findings.note(ended);
        return Ok(findings);
    }
    live.machine.cut_power()?;
    drop(live);
    let target = run.disk(&wanted.disk)?.serial();
    let unlock = Unlock::from_answers(answers, wanted.encrypt)?;
    boot_without_medium(run, case, cut.firmware_boots, &mut findings)?;
    let mut again = run.open_live(&case.machine, &[])?;
    found_unfinished(&mut again.engine, cut, &mut findings)?;
    let after = snapshot_partitions(run, &mut again.agent)?;
    let may_add = case
        .install
        .as_ref()
        .map(|install| install.esp_may_add.as_slice())
        .unwrap_or_default();
    let allow = Allowances {
        shrunk: shrink_target(&target, requested.kind),
        esp_may_add: may_add,
    };
    kept_partitions(&run.fixture.before, &after, &allow, &mut findings);
    let Some(action) = cut.act else {
        return Ok(findings);
    };
    again.engine.expect_taken(
        Request::Unfinished { action },
        "the unfinished-install action",
    )?;
    let finished = FinishedInstall {
        target: &wanted.disk,
        requested: &requested,
        unlock: unlock.as_ref(),
    };
    act(run, case, again, action, &finished, answers, &mut findings)?;
    Ok(findings)
}

struct FinishedInstall<'cut> {
    target: &'cut str,
    requested: &'cut RequestedPlan,
    unlock: Option<&'cut Unlock>,
}

fn drive_to_cut(
    live: &mut LiveSession,
    at: &CutPoint,
    answers: &[Value],
    bitlocker_tick: bool,
) -> anyhow::Result<Stop> {
    let agent = &mut live.agent;
    let mut halt = |session: &EngineSession| -> anyhow::Result<bool> {
        match at {
            CutPoint::Before { .. } | CutPoint::Phase { .. } => hook_paused(agent),
            CutPoint::Progress { step, at_percent } => step_reached(session, *step, *at_percent),
        }
    };
    Autopilot::new(answers, bitlocker_tick).drive(&mut live.engine, INSTALL_LIMIT, &mut halt)
}

fn hook_paused(agent: &mut Agent) -> anyhow::Result<bool> {
    Ok(agent
        .run(&format!("{HOOK_TOOL} paused"), &[], HOOK_POLL_LIMIT)?
        .succeeded())
}

fn step_reached(session: &EngineSession, step: Step, at_percent: u64) -> anyhow::Result<bool> {
    let state = session.install_state()?;
    Ok(match state.steps.get(&step) {
        Some(StepStatus::Running {
            progress: Some(progress),
        }) => progress.done * PERCENT >= at_percent * progress.total,
        Some(StepStatus::Done) => true,
        _ => false,
    })
}

fn boot_without_medium(
    run: &mut CaseRun<'_>,
    case: &Case,
    expected: BootsAfterCut,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    let before = BootVariables::parse(&run.fixture.before.firmware)?;
    let previous = before
        .first_kept()
        .and_then(|entry| run.fixture.spec.neighbours.get(&entry.description))
        .map(|standin| standin_marker(standin));
    let mut machine = run.boot_disks(&case.machine)?;
    let mars = [PROMPT_MARK, CHECKS_DONE_MARK];
    match (expected, previous) {
        (BootsAfterCut::Mars, _) => {
            if machine.serial.wait_for(&mars, AFTER_CUT_WAIT)?.is_none() {
                findings.note("after the cut, the firmware didn't start Mars".to_owned());
            }
        }
        (BootsAfterCut::Previous, Some(marker)) => {
            if machine
                .serial
                .wait_for(&[marker.as_str()], AFTER_CUT_WAIT)?
                .is_none()
            {
                findings.note(format!(
                    "after the cut, the firmware didn't start {marker} as before"
                ));
            }
        }
        (BootsAfterCut::Previous, None) => {
            if machine.serial.wait_for(&mars, QUIET_WAIT)?.is_some() {
                findings.note("after the cut, Mars started though the firmware should start what it did before".to_owned());
            }
        }
    }
    machine.screenshot("after-cut")?;
    machine.cut_power()
}

fn found_unfinished(
    engine: &mut EngineSession,
    cut: &CutCase,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    engine.wait_for(
        SETTLE_WAIT,
        "the engine to settle after the cut",
        |session| match session.phase() {
            Some(Phase::Unfinished) => session.unfinished.is_some(),
            Some(Phase::Booting) | None => false,
            Some(_) => true,
        },
    )?;
    match (&cut.unfinished, &engine.unfinished) {
        (None, None) => {}
        (None, Some(found)) => findings.note(format!(
            "an unfinished install was offered: {:?}",
            found.stage
        )),
        (Some(expected), None) => findings.note(format!(
            "no unfinished install was found, expected {:?}",
            expected.stage
        )),
        (Some(expected), Some(found)) => {
            findings.expect_equal("the unfinished stage", &expected.stage, &found.stage);
            findings.expect_equal("the unfinished offers", &expected.offers, &found.offers);
        }
    }
    Ok(())
}

fn snapshot_partitions(run: &CaseRun<'_>, agent: &mut Agent) -> anyhow::Result<Snapshot> {
    let requests: Vec<DiskRequest> = run
        .fixture
        .spec
        .disks
        .iter()
        .map(|disk| DiskRequest {
            serial: disk.serial(),
            whole: false,
        })
        .collect();
    Snapshot::take(agent, &requests, FileCheck::Skip)
}

fn shrink_target(target: &str, kind: PlanKind) -> Option<Shrunk> {
    written_disk::shrunk(target, kind).map(|shrunk| Shrunk {
        keeps_bytes: None,
        ..shrunk
    })
}

fn ended_early(stop: Stop, cut: &CutCase) -> Option<String> {
    match stop {
        Stop::Halted => None,
        Stop::Done => Some(format!("the install ended before reaching {:?}", cut.at)),
        Stop::Failed(failure) => Some(format!(
            "the install failed before the cut: {:?} in {:?}",
            failure.code, failure.step
        )),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
fn act(
    run: &mut CaseRun<'_>,
    case: &Case,
    mut again: LiveSession,
    action: UnfinishedAction,
    finished: &FinishedInstall<'_>,
    answers: &[Value],
    findings: &mut Findings,
) -> anyhow::Result<()> {
    match action {
        UnfinishedAction::Leave => Ok(()),
        UnfinishedAction::Forget => anyhow::bail!("a cut case never forgets the install record"),
        UnfinishedAction::Remove => {
            again
                .engine
                .wait_for(SETTLE_WAIT, "the removal", |session| {
                    session.phase() == Some(Phase::Scanning)
                })?;
            let after = snapshot_partitions(run, &mut again.agent)?;
            let target = run.disk(finished.target)?.serial();
            let allow = Allowances {
                shrunk: shrink_target(&target, finished.requested.kind),
                esp_may_add: &[],
            };
            kept_partitions(&run.fixture.before, &after, &allow, findings);
            no_new_partitions(&run.fixture.before, &after, findings);
            compare_boot_entries(
                &BootVariables::parse(&run.fixture.before.firmware)?,
                &BootVariables::parse(&after.firmware)?,
                FirmwareOutcome::NoEntry,
                findings,
            );
            Ok(())
        }
        UnfinishedAction::InstallAgain | UnfinishedAction::Finish => {
            let stop = Autopilot::new(answers, case.bitlocker_tick).drive(
                &mut again.engine,
                INSTALL_LIMIT,
                &mut |_| Ok(false),
            )?;
            again.keep_install_log(&run.logs.join("install-again.log"))?;
            if !installed(stop, None, findings) {
                return Ok(());
            }
            let fallback = ExpectedInstall::default();
            let expected = case.install.as_ref().unwrap_or(&fallback);
            let replanned = again.engine.plan.take();
            let body: &PlanBody = replanned
                .as_ref()
                .map_or(&finished.requested.offered.plan.body, |offered| {
                    &offered.plan.body
                });
            let written = Written {
                target: finished.target,
                kind: finished.requested.kind,
                plan: body,
            };
            written_disk::check(run, &mut again, &written, expected, findings)?;
            again.power_off()?;
            boot_and_check(
                run,
                &case.machine,
                finished.unlock,
                body,
                expected,
                findings,
            )
        }
    }
}
