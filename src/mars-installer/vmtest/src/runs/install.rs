use std::time::Duration;
use std::time::Instant;

use mars_install_proto::ErrorCode;
use serde_json::Value;

use super::case_run::CaseRun;
use super::case_run::LiveSession;
use super::case_run::Scan;
use super::installed_boot::Unlock;
use super::installed_boot::boot_and_check;
use super::installed_boot::boot_neighbours;
use super::plan_request;
use super::plan_request::PlanAnswer;
use super::refusals;
use super::written_disk;
use super::written_disk::Written;
use crate::engine::Autopilot;
use crate::engine::Stop;
use crate::findings::Findings;
use crate::guest::BootVariables;
use crate::guest::DiskRequest;
use crate::guest::FileCheck;
use crate::guest::Snapshot;
use crate::guest::compare_boot_entries;
use crate::guest::identical_disks;
use crate::matrix::Case;
use crate::matrix::FirmwareOutcome;
use crate::matrix::ScanOnly;

pub(crate) const INSTALL_LIMIT: Duration = Duration::from_hours(3);

#[expect(
    clippy::too_many_lines,
    reason = "the case is one straight line of early-returning steps that each read what the last one made"
)]
pub(crate) fn run(
    run: &mut CaseRun<'_>,
    case: &Case,
    answers: &[Value],
) -> anyhow::Result<Findings> {
    let mut findings = Findings::default();
    let mut live = run.open_live(&case.machine, &case.prepare)?;
    let scan = if case.prepare.is_empty() {
        Scan::AsBooted
    } else {
        Scan::Fresh
    };
    let scanned = live.scan(scan)?;
    run.timings.mark("boot_to_scan", live.machine.started());
    refusals::check(&scanned, &case.refused, &live.paths, &mut findings);
    if let Some(scan_only) = &case.scan_only {
        rescan_and_idle(&mut live, scan_only)?;
    }
    let Some(wanted) = &case.plan else {
        nothing_written(run, &mut live, &mut findings)?;
        return Ok(findings);
    };
    let requested = match plan_request::request(&mut live.engine, &scanned, wanted, &live.paths)? {
        PlanAnswer::Refused(refused) => {
            plan_request::check_refusal(&refused, case.plan_refused.as_ref(), &mut findings);
            nothing_written(run, &mut live, &mut findings)?;
            return Ok(findings);
        }
        PlanAnswer::Offered(requested) => requested,
    };
    if let Some(expected) = &case.plan_refused {
        findings.note(format!(
            "the plan was offered, expected it refused with {}",
            expected.code
        ));
        return Ok(findings);
    }
    let confirmed = Instant::now();
    let stop = Autopilot::new(answers, case.bitlocker_tick).drive(
        &mut live.engine,
        INSTALL_LIMIT,
        &mut |_| Ok(false),
    )?;
    live.keep_install_log(&run.logs.join("install.log"))?;
    if !installed(stop, case.error, &mut findings) {
        return Ok(findings);
    }
    run.timings.mark("confirm_to_done", confirmed);
    run.timings.mark("boot_to_ready", live.machine.started());
    let Some(expected) = &case.install else {
        return Ok(findings);
    };
    let body = &requested.offered.plan.body;
    let written = Written {
        target: &wanted.disk,
        kind: requested.kind,
        plan: body,
    };
    written_disk::check(run, &mut live, &written, expected, &mut findings)?;
    live.power_off()?;
    let unlock = Unlock::from_answers(answers, body.encrypt)?;
    boot_and_check(
        run,
        &case.machine,
        unlock.as_ref(),
        body,
        expected,
        &mut findings,
    )?;
    boot_neighbours(run, &case.machine, &expected.neighbours, &mut findings)?;
    Ok(findings)
}

pub(crate) fn installed(
    stop: Stop,
    expected_error: Option<ErrorCode>,
    findings: &mut Findings,
) -> bool {
    match (stop, expected_error) {
        (Stop::Done, None) => true,
        (Stop::Done, Some(code)) => {
            findings.note(format!(
                "installed, expected the engine to stop with {code:?}"
            ));
            false
        }
        (Stop::Failed(failure), Some(code)) if failure.code == code => false,
        (Stop::Failed(failure), _) => {
            findings.note(format!(
                "the install failed: {:?} in {:?}, disk {:?}, {:?}",
                failure.code, failure.step, failure.disk_effect, failure.detail
            ));
            false
        }
        (Stop::Halted, _) => {
            findings.note("the install halted without a cut point".to_owned());
            false
        }
    }
}

fn rescan_and_idle(live: &mut LiveSession, scan_only: &ScanOnly) -> anyhow::Result<()> {
    for _ in 0..scan_only.rescans {
        live.scan(Scan::Fresh)?;
    }
    let deadline = Instant::now() + Duration::from_secs(scan_only.idle_s);
    while live.engine.pump(deadline)? {}
    Ok(())
}

fn nothing_written(
    run: &CaseRun<'_>,
    live: &mut LiveSession,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    let requests: Vec<DiskRequest> = run
        .fixture
        .spec
        .disks
        .iter()
        .map(|disk| DiskRequest {
            serial: disk.serial(),
            whole: true,
        })
        .collect();
    let after = Snapshot::take(&mut live.agent, &requests, FileCheck::Skip)?;
    let serials: Vec<String> = requests.into_iter().map(|request| request.serial).collect();
    identical_disks(&run.fixture.before, &after, &serials, findings);
    compare_boot_entries(
        &BootVariables::parse(&run.fixture.before.firmware)?,
        &BootVariables::parse(&after.firmware)?,
        FirmwareOutcome::NoEntry,
        findings,
    );
    Ok(())
}
