use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::Context;
use mars_install_proto::Availability;
use mars_install_proto::BesideKind;
use mars_install_proto::Disk;
use mars_install_proto::Machine as ScannedMachine;
use mars_install_proto::PlanKind;
use mars_install_proto::Region;
use mars_install_proto::Request;
use mars_install_proto::RequestRefusal;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::shrink_check_key;

use crate::engine::EngineSession;
use crate::engine::OfferedPlan;
use crate::engine::REPLY_WAIT;
use crate::engine::describe;
use crate::findings::Findings;
use crate::matrix::ExpectedRequestRefusal;
use crate::matrix::PlanRequest;
use crate::matrix::PlanShape;

const PLAN_WAIT: Duration = Duration::from_mins(5);
const SHRINK_CHECK_WAIT: Duration = Duration::from_hours(1);

pub(crate) struct RequestedPlan {
    pub(crate) kind: PlanKind,
    pub(crate) offered: OfferedPlan,
}

pub(crate) enum PlanAnswer {
    Offered(Box<RequestedPlan>),
    Refused(RequestRefusal),
}

pub(crate) fn scanned_disk<'scan>(
    scanned: &'scan ScannedMachine,
    paths: &BTreeMap<String, String>,
    name: &str,
) -> anyhow::Result<&'scan Disk> {
    let path = paths
        .get(name)
        .with_context(|| format!("the guest has no disk {name}"))?;
    scanned
        .disks
        .iter()
        .find(|disk| &disk.path == path)
        .with_context(|| format!("the scan doesn't list disk {name} ({path})"))
}

pub(crate) fn request(
    session: &mut EngineSession,
    scanned: &ScannedMachine,
    wanted: &PlanRequest,
    paths: &BTreeMap<String, String>,
) -> anyhow::Result<PlanAnswer> {
    let disk = scanned_disk(scanned, paths, &wanted.disk)?;
    let sequence = disk
        .sequence
        .with_context(|| format!("the scan gives {} no disk sequence number", disk.path))?;
    let kind = match wanted.kind {
        PlanShape::Whole => PlanKind::Whole,
        PlanShape::FreeSpace => PlanKind::FreeSpace {
            region: largest_free_region(disk)?,
        },
        PlanShape::Shrink => shrink_kind(session, disk, sequence, wanted)?,
    };
    session.plan = None;
    let plan = Request::Plan {
        disk: disk.id.clone(),
        sequence,
        kind,
        encrypt: wanted.encrypt,
    };
    if let Some(refused) = session.request(plan, REPLY_WAIT)? {
        return Ok(PlanAnswer::Refused(refused));
    }
    session.wait_for(PLAN_WAIT, "the plan", |session| session.plan.is_some())?;
    let offered = session.plan.clone().context("the engine sent no plan")?;
    Ok(PlanAnswer::Offered(Box::new(RequestedPlan {
        kind,
        offered,
    })))
}

pub(crate) fn check_refusal(
    refused: &RequestRefusal,
    expected: Option<&ExpectedRequestRefusal>,
    findings: &mut Findings,
) {
    let wire = serde_json::to_value(refused).expect("a refusal serialises");
    let Some(expected) = expected else {
        findings.note(format!(
            "the engine refused the plan: {}",
            describe(refused)
        ));
        return;
    };
    findings.expect_equal(
        "the plan's refusal",
        &Some(expected.code.as_str()),
        &wire["code"].as_str(),
    );
    if let Some(why) = &expected.why {
        findings.expect_equal(
            "the plan's refusal reason",
            &Some(why.as_str()),
            &wire["why"]["code"].as_str(),
        );
    }
}

fn largest_free_region(disk: &Disk) -> anyhow::Result<Region> {
    disk.beside
        .iter()
        .filter(|option| option.availability == Availability::Available)
        .filter_map(|option| match option.kind {
            BesideKind::FreeSpace { region } => Some(region),
            BesideKind::Shrink { .. } => None,
        })
        .max_by_key(|region| region.size_bytes)
        .with_context(|| format!("the scan offers no free space on {}", disk.path))
}

fn shrink_kind(
    session: &mut EngineSession,
    disk: &Disk,
    sequence: u64,
    wanted: &PlanRequest,
) -> anyhow::Result<PlanKind> {
    let partition = wanted
        .partition
        .context("a shrink plan names its partition")?;
    let (min_keep_bytes, max_keep_bytes, needs_check) = disk
        .beside
        .iter()
        .filter(|option| option.availability == Availability::Available)
        .find_map(|option| match option.kind {
            BesideKind::Shrink {
                partition: offered,
                min_keep_bytes,
                max_keep_bytes,
                needs_check,
            } if offered == partition => Some((min_keep_bytes, max_keep_bytes, needs_check)),
            _ => None,
        })
        .with_context(|| {
            format!(
                "the scan offers no shrink of partition {partition} on {}",
                disk.path
            )
        })?;
    let (min_keep_bytes, max_keep_bytes) = if needs_check {
        checked_bounds(session, disk, sequence, partition)?
    } else {
        (min_keep_bytes, max_keep_bytes)
    };
    Ok(PlanKind::Shrink {
        partition,
        keeps_bytes: wanted.keep.pick(min_keep_bytes, max_keep_bytes),
    })
}

fn checked_bounds(
    session: &mut EngineSession,
    disk: &Disk,
    sequence: u64,
    partition: u32,
) -> anyhow::Result<(u64, u64)> {
    let key = shrink_check_key(&disk.id, partition);
    let check = Request::CheckShrink {
        disk: disk.id.clone(),
        sequence,
        partition,
    };
    if let Some(refused) = session.request(check, REPLY_WAIT)? {
        anyhow::bail!("the engine refused check_shrink: {}", describe(&refused));
    }
    let status = |session: &EngineSession| {
        session
            .install_state()
            .ok()
            .and_then(|state| state.shrink_checks.get(&key).cloned())
    };
    session.wait_for(SHRINK_CHECK_WAIT, "the shrink check", |session| {
        matches!(
            status(session),
            Some(ShrinkCheckStatus::Done { .. } | ShrinkCheckStatus::Failed { .. })
        )
    })?;
    match status(session) {
        Some(ShrinkCheckStatus::Done {
            min_keep_bytes,
            max_keep_bytes,
        }) => Ok((min_keep_bytes, max_keep_bytes)),
        Some(ShrinkCheckStatus::Failed { why }) => {
            anyhow::bail!("the shrink check refused: {why:?}")
        }
        _ => anyhow::bail!("the shrink check ended without a result"),
    }
}
