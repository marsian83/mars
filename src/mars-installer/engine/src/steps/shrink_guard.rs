use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::PlannedShrink;
use mars_install_proto::UnfinishedAction;

use super::StepContext;
use super::StepError;
use crate::devices::Devices;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::runner::Runner;
use crate::scan::PowerRefusal;

pub(crate) fn power_error(refusal: &PowerRefusal, effect: DiskEffect) -> StepError {
    StepError::new(ErrorCode::PowerLost, effect)
        .because(FailureReason::OnBattery)
        .with_line(refusal.to_string())
}

pub(crate) async fn write_phase<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    record: &NvramRecord,
    phase: Phase,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let next = NvramRecord {
        phase,
        ..record.clone()
    };
    next.write(&*ctx.efivars).await.map_err(|error| {
        StepError::new(ErrorCode::FirmwareRefused, effect.clone()).with_line(error.to_string())
    })
}

pub(crate) fn shrunk_change(shrink: &PlannedShrink) -> DiskChange {
    DiskChange::PartitionShrunk {
        partuuid: shrink.partuuid.clone(),
        from_bytes: shrink.old_size_bytes,
        to_bytes: shrink.new_size_bytes,
    }
}

pub(crate) fn neighbour_unverified(shrink: &PlannedShrink) -> DiskEffect {
    DiskEffect::ChangedSafely {
        changes: vec![DiskChange::NeighbourUnverified {
            partuuid: shrink.partuuid.clone(),
        }],
    }
}

pub(crate) fn repaired_effect(shrink: &PlannedShrink) -> DiskEffect {
    DiskEffect::ChangedSafely {
        changes: vec![DiskChange::FilesystemRepaired {
            partuuid: shrink.partuuid.clone(),
        }],
    }
}

pub(crate) fn checked_only_effect() -> DiskEffect {
    DiskEffect::ChangedSafely {
        changes: Vec::new(),
    }
}

pub(crate) fn cut_short() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![UnfinishedAction::Leave],
    }
}
