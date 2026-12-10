use std::collections::HashMap;

use mars_install_proto::Refusal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiskBeside {
    pub(super) refusal: Option<Refusal>,
    pub(super) in_use: Vec<(String, Refusal)>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct BesideView {
    disks: HashMap<String, DiskBeside>,
}

impl BesideView {
    pub(super) fn record(&mut self, disk_path: &str, beside: DiskBeside) {
        self.disks.insert(disk_path.to_owned(), beside);
    }

    pub(super) fn refuse(&mut self, disk_path: &str, why: Refusal) {
        if let Some(beside) = self.disks.get_mut(disk_path) {
            beside.refusal = Some(why);
        }
    }

    pub(crate) fn refusal(&self, disk_path: &str, shrink_target: Option<&str>) -> Option<Refusal> {
        let Some(beside) = self.disks.get(disk_path) else {
            return Some(Refusal::CantTell {
                what: disk_path.to_owned(),
            });
        };
        beside.refusal.clone().or_else(|| {
            shrink_target.and_then(|partition_path| self.in_use_refusal(disk_path, partition_path))
        })
    }

    pub(crate) fn in_use_refusal(&self, disk_path: &str, partition_path: &str) -> Option<Refusal> {
        self.disks
            .get(disk_path)?
            .in_use
            .iter()
            .find(|(path, _)| path == partition_path)
            .map(|(_, why)| why.clone())
    }
}
