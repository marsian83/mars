use std::fs;
use std::time::Duration;

use mars_install_proto::PartitionRole;
use mars_install_proto::PlanBody;
use mars_install_proto::PlanKind;
use serde_json::Value;

use super::case_run::CaseRun;
use super::case_run::LiveSession;
use crate::findings::Findings;
use crate::guest::Agent;
use crate::guest::Allowances;
use crate::guest::BootVariables;
use crate::guest::DiskRequest;
use crate::guest::FileCheck;
use crate::guest::Shrunk;
use crate::guest::Snapshot;
use crate::guest::compare_boot_entries;
use crate::guest::identical_disks;
use crate::guest::kept_partitions;
use crate::guest::planned_partitions;
use crate::matrix::DiskSpec;
use crate::matrix::ExpectedInstall;

const LUKS_WAIT: Duration = Duration::from_mins(1);
const OUR_KEY_SLOTS: [&str; 2] = ["0", "1"];

pub(crate) struct Written<'plan> {
    pub(crate) target: &'plan str,
    pub(crate) kind: PlanKind,
    pub(crate) plan: &'plan PlanBody,
}

pub(crate) fn check(
    run: &CaseRun<'_>,
    live: &mut LiveSession,
    written: &Written<'_>,
    expected: &ExpectedInstall,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    let spec = &run.fixture.spec;
    let requests: Vec<DiskRequest> = spec
        .disks
        .iter()
        .map(|disk| DiskRequest {
            serial: disk.serial(),
            whole: expected.identical_disks.contains(&disk.name),
        })
        .collect();
    let files = if expected.verify_files {
        FileCheck::Verify
    } else {
        FileCheck::Skip
    };
    let after = Snapshot::take(&mut live.agent, &requests, files)?;
    fs::write(
        run.logs.join("after-install.json"),
        serde_json::to_vec_pretty(&after)?,
    )?;
    let target = run.disk(written.target)?.serial();
    let before = &run.fixture.before;
    let allow = Allowances {
        shrunk: shrunk(&target, written.kind),
        esp_may_add: &expected.esp_may_add,
    };
    kept_partitions(before, &after, &allow, findings);
    let identical: Vec<String> = expected
        .identical_disks
        .iter()
        .map(|name| run.disk(name).map(DiskSpec::serial))
        .collect::<anyhow::Result<_>>()?;
    identical_disks(before, &after, &identical, findings);
    match after.disk(&target) {
        Some(disk) => planned_partitions(written.plan, disk, findings),
        None => findings.note(format!("the target disk {target} is gone")),
    }
    compare_boot_entries(
        &BootVariables::parse(&before.firmware)?,
        &BootVariables::parse(&after.firmware)?,
        expected.firmware,
        findings,
    );
    if after.has_install_record() {
        findings.note("the MarsInstall NVRAM record outlived the install".to_owned());
    }
    if written.plan.encrypt {
        key_slots(&mut live.agent, written.plan, findings)?;
    }
    Ok(())
}

pub(crate) fn shrunk(target: &str, kind: PlanKind) -> Option<Shrunk> {
    match kind {
        PlanKind::Shrink {
            partition,
            keeps_bytes,
        } => Some(Shrunk {
            serial: target.to_owned(),
            number: partition,
            keeps_bytes: Some(keeps_bytes),
        }),
        PlanKind::Whole | PlanKind::FreeSpace { .. } => None,
    }
}

fn key_slots(agent: &mut Agent, plan: &PlanBody, findings: &mut Findings) -> anyhow::Result<()> {
    let Some(root) = plan
        .partitions
        .iter()
        .find(|partition| partition.role == PartitionRole::Root)
    else {
        findings.note("the plan has no root partition".to_owned());
        return Ok(());
    };
    let device = format!(
        "/dev/disk/by-partuuid/{}",
        root.partuuid.to_ascii_lowercase()
    );
    let dump: Value = serde_json::from_str(&agent.output(
        &format!("cryptsetup luksDump --dump-json-metadata '{device}'"),
        LUKS_WAIT,
    )?)?;
    let slots: Vec<&str> = dump["keyslots"]
        .as_object()
        .map(|slots| slots.keys().map(String::as_str).collect())
        .unwrap_or_default();
    findings.expect_equal(
        "LUKS key slots (the temporary key gone)",
        OUR_KEY_SLOTS.as_slice(),
        slots.as_slice(),
    );
    let uuid = agent.output(&format!("cryptsetup luksUUID '{device}'"), LUKS_WAIT)?;
    findings.expect_equal("LUKS UUID", &plan.luks_uuid.as_deref(), &Some(uuid.trim()));
    Ok(())
}
