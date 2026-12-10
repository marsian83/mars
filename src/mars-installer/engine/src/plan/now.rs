use std::sync::Arc;

use mars_efi::Guid;
use mars_efi::VariableName;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::Refusal;

use super::BesideState;
use super::ChosenDisk;
use super::FreshPlanError;
use super::PlanError;
use super::beside_gates::options_for;
use super::beside_plan::plan_beside;
use super::plan_whole_disk_now;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::scan;
use crate::scan::DiskSurvey;
use crate::scan::Scan;
use crate::scan::ScanError;
use crate::scan::ScannedDisk;
use crate::scan::Survey;
use crate::scan::SurveyInputs;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::steps::StepContext;
use crate::steps::preflight::nvram_writes_work;
use crate::steps::preflight::snapshot_now;

const SYSTEMD_VENDOR: &str = "8cf2644b-4b0b-428f-9387-6d876050dc67";
const HIBERNATE_LOCATION: &str = "HibernateLocation";

pub(crate) async fn nvram_writable<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
) -> bool {
    if let Some(known) = state.nvram_known() {
        return known;
    }
    let store = Arc::clone(&ctx.efivars);
    let tested = tokio::task::spawn_blocking(move || nvram_writes_work(&*store).is_ok())
        .await
        .unwrap_or(false);
    state.nvram_learned(tested)
}

async fn hibernate_location_set<R: Runner, D: Devices>(ctx: &StepContext<R, D>) -> bool {
    let Ok(vendor) = SYSTEMD_VENDOR.parse::<Guid>() else {
        return true;
    };
    let name = VariableName {
        name: HIBERNATE_LOCATION.to_owned(),
        vendor,
    };
    let store = Arc::clone(&ctx.efivars);
    tokio::task::spawn_blocking(move || store.read(&name))
        .await
        .map_or(true, |read| !matches!(read, Ok(None)))
}

pub(crate) async fn scan_and_survey<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
) -> Result<(Scan, Survey), ScanError> {
    let scan = scan::scan(&ctx.runner, &ctx.devices, &ctx.system).await?;
    let snapshot = snapshot_now(&ctx.efivars).await.ok();
    let inputs = SurveyInputs {
        snapshot: snapshot.as_ref(),
        nvram_ok: snapshot.is_some() && nvram_writable(ctx, state).await,
        hibernate_location_set: hibernate_location_set(ctx).await,
        disks: &ctx.disks,
        power_supplies: &ctx.system.power_supplies,
        work_dir: &ctx.work_dir,
    };
    let survey = scan::survey_machine(&ctx.runner, &scan, &inputs).await?;
    Ok((scan, survey))
}

pub async fn scan_machine<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
) -> Result<Scan, ScanError> {
    Ok(scan_filled(ctx, state).await?.0)
}

pub(crate) async fn scan_filled<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
) -> Result<(Scan, Survey), ScanError> {
    let (mut scan, survey) = scan_and_survey(ctx, state).await?;
    for (disk, surveyed) in scan.disks.iter_mut().zip(&survey.disks) {
        let options = options_for(disk, surveyed, &survey, state);
        disk.view.beside = options;
        name_partitions(disk, surveyed);
    }
    Ok((scan, survey))
}

fn name_partitions(disk: &mut ScannedDisk, surveyed: &DiskSurvey) {
    for (number, system) in &surveyed.neighbours {
        if let Some(partition) = disk
            .view
            .partitions
            .iter_mut()
            .find(|partition| partition.number == Some(*number))
        {
            partition.system = Some(system.clone());
        }
    }
}

pub async fn plan_now<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    request: &PlanRequest,
) -> Result<Plan, PlanRefusal> {
    if request.kind == PlanKind::Whole {
        let chosen = ChosenDisk {
            id: request.disk.clone(),
            sequence: request.sequence,
        };
        return plan_whole_disk_now(
            &ctx.runner,
            &ctx.devices,
            &ctx.system,
            &chosen,
            request.encrypt,
        )
        .await
        .map_err(whole_refusal);
    }
    let (scan, survey) = scan_filled(ctx, state)
        .await
        .map_err(|_| PlanRefusal::CantRead)?;
    let index = scan
        .disks
        .iter()
        .position(|disk| {
            disk.view.id == request.disk && disk.view.sequence == Some(request.sequence)
        })
        .ok_or(PlanRefusal::DiskGone)?;
    let (disk, surveyed) = (&scan.disks[index], &survey.disks[index]);
    let reading = (disk.clone(), ctx.system.clone(), Arc::clone(&ctx.disks));
    let fingerprint =
        tokio::task::spawn_blocking(move || reading.2.fingerprint(&reading.0, &reading.1))
            .await
            .map_err(|_| PlanRefusal::CantRead)?
            .map_err(|_| PlanRefusal::DiskChanged)?;
    plan_beside(
        disk,
        surveyed,
        &survey,
        state,
        &fingerprint,
        (&request.kind, request.encrypt),
    )
}

fn whole_refusal(error: FreshPlanError) -> PlanRefusal {
    match error {
        FreshPlanError::DiskGone(_) => PlanRefusal::DiskGone,
        FreshPlanError::Plan(PlanError::Refused(why)) => PlanRefusal::Refused(why),
        FreshPlanError::Plan(PlanError::NoRoom) => PlanRefusal::Refused(Refusal::NoRoom {
            need_bytes: 0,
            have_bytes: 0,
        }),
        FreshPlanError::Plan(_) | FreshPlanError::Fingerprint(_) => PlanRefusal::DiskChanged,
        FreshPlanError::Scan(_) | FreshPlanError::Interrupted => PlanRefusal::CantRead,
    }
}
