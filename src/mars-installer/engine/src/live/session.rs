use std::collections::VecDeque;
use std::path::PathBuf;

use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;

use crate::plan::ChosenDisk;
use crate::steps::Partitioned;
use crate::steps::Prepared;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::target::HardwareClock;
use crate::steps::target::InstalledDisk;
use crate::steps::target::Released;
use crate::steps::target::SwapFile;
use crate::steps::target::TargetSystem;
use crate::steps::write_image::ImageWritten;

const PLANS_REMEMBERED: usize = 64;

pub(super) struct Session {
    pub(super) digest: String,
    pub(super) chosen: ChosenDisk,
    pub(super) clock: HardwareClock,
    pub(super) prepared: Prepared,
    pub(super) partitioned: Option<Partitioned>,
    pub(super) opened: Option<OpenedRoot>,
    pub(super) written: Option<ImageWritten>,
    pub(super) installed: Option<Installed>,
    pub(super) released: Option<Released>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenedRoot {
    pub(super) root_device: String,
    pub(super) esp_mount: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Installed {
    pub(super) target: TargetSystem,
    pub(super) swap: Option<SwapFile>,
    pub(super) console_keymap: String,
    pub(super) packages: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct PlansSeen(VecDeque<(String, ChosenDisk)>);

impl PlansSeen {
    pub(super) fn remember(&mut self, plan: &Plan, sequence: u64) {
        let chosen = ChosenDisk {
            id: plan.body.disk.clone(),
            sequence,
        };
        self.0.retain(|(digest, _)| *digest != plan.digest);
        if self.0.len() == PLANS_REMEMBERED {
            self.0.pop_front();
        }
        self.0.push_back((plan.digest.clone(), chosen));
    }

    pub(super) fn chosen_for(&self, plan: &Plan) -> Option<ChosenDisk> {
        self.0
            .iter()
            .find(|(digest, chosen)| *digest == plan.digest && chosen.id == plan.body.disk)
            .map(|(_, chosen)| chosen.clone())
    }
}

impl Session {
    pub(super) fn installed_disk(
        &self,
        plan: &Plan,
        effect: &DiskEffect,
    ) -> Result<InstalledDisk, StepError> {
        let sector_bytes = self.prepared.target.disk().view.logical_sector_bytes;
        InstalledDisk::from_plan(&plan.body, sector_bytes, self.prepared.kept.clone()).map_err(
            |error| {
                StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(error.to_string())
            },
        )
    }

    pub(super) fn partitioned(&self, effect: &DiskEffect) -> Result<&Partitioned, StepError> {
        self.partitioned
            .as_ref()
            .ok_or_else(|| out_of_order("the disk is not partitioned yet", effect))
    }

    pub(super) fn opened(&self, effect: &DiskEffect) -> Result<&OpenedRoot, StepError> {
        self.opened
            .as_ref()
            .ok_or_else(|| out_of_order("the root is not formatted and open yet", effect))
    }

    pub(super) fn installed(&self, effect: &DiskEffect) -> Result<&Installed, StepError> {
        self.installed
            .as_ref()
            .ok_or_else(|| out_of_order("the answers are not applied yet", effect))
    }
}

pub(super) fn out_of_order(what: &str, effect: &DiskEffect) -> StepError {
    StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(what.to_owned())
}

#[cfg(test)]
mod tests {
    use mars_install_proto::DiskId;
    use mars_install_proto::PlanBody;

    use super::*;

    fn plan(disk: &str, digest: &str) -> Plan {
        Plan {
            body: PlanBody {
                disk: DiskId(disk.to_owned()),
                path: format!("/dev/{disk}"),
                model: "Alice's disk".to_owned(),
                size_bytes: 1 << 40,
                typed_word: None,
                encrypt: true,
                partitions: Vec::new(),
                esp_volume_id: "ABCD1234".to_owned(),
                luks_uuid: None,
                signature: None,
                lost: Vec::new(),
                beside: None,
            },
            digest: digest.to_owned(),
        }
    }

    #[test]
    fn a_plan_is_known_by_its_digest_and_disk_only() {
        let mut seen = PlansSeen::default();
        seen.remember(&plan("nvme0n1", "d1"), 7);
        assert_eq!(
            seen.chosen_for(&plan("nvme0n1", "d1")).map(|c| c.sequence),
            Some(7)
        );
        assert_eq!(seen.chosen_for(&plan("sda", "d1")), None);
        assert_eq!(seen.chosen_for(&plan("nvme0n1", "d2")), None);
    }

    #[test]
    fn only_the_newest_plans_are_kept() {
        let mut seen = PlansSeen::default();
        for number in 0..=PLANS_REMEMBERED {
            seen.remember(&plan("sda", &number.to_string()), 1);
        }
        assert_eq!(seen.chosen_for(&plan("sda", "0")), None);
        assert!(seen.chosen_for(&plan("sda", "1")).is_some());
    }
}
