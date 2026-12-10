use std::collections::BTreeMap;

use mars_install_proto::PartitionRole;
use mars_install_proto::PlanBody;

use super::snapshot::DiskSnapshot;
use super::snapshot::PartitionSnapshot;
use super::snapshot::Snapshot;
use crate::findings::Findings;

const ROOT_NAME_WHEN_DONE: &str = "mars-root";

pub(crate) struct Allowances<'case> {
    pub(crate) shrunk: Option<Shrunk>,
    pub(crate) esp_may_add: &'case [String],
}

pub(crate) struct Shrunk {
    pub(crate) serial: String,
    pub(crate) number: u32,
    pub(crate) keeps_bytes: Option<u64>,
}

pub(crate) fn kept_partitions(
    before: &Snapshot,
    after: &Snapshot,
    allow: &Allowances<'_>,
    findings: &mut Findings,
) {
    for disk in &before.disks {
        let Some(now) = after.disk(&disk.serial) else {
            findings.note(format!("disk {} is gone", disk.serial));
            continue;
        };
        for partition in &disk.partitions {
            let what = format!(
                "{} partition {} ({})",
                disk.serial, partition.number, partition.key
            );
            let Some(found) = now
                .partitions
                .iter()
                .find(|candidate| candidate.key == partition.key)
            else {
                findings.note(format!("{what} is gone"));
                continue;
            };
            let shrunk = allow
                .shrunk
                .as_ref()
                .filter(|shrunk| shrunk.serial == disk.serial && shrunk.number == partition.number);
            let kept = KeptPartition {
                what: &what,
                before: partition,
                after: found,
                sector_bytes: disk.sector_bytes,
            };
            match shrunk {
                Some(shrunk) => kept.shrunk_to(shrunk.keeps_bytes, findings),
                None => kept.untouched(allow.esp_may_add, findings),
            }
        }
    }
}

pub(crate) fn no_new_partitions(before: &Snapshot, after: &Snapshot, findings: &mut Findings) {
    for disk in &after.disks {
        let known: Vec<&str> = before
            .disk(&disk.serial)
            .map(|was| {
                was.partitions
                    .iter()
                    .map(|partition| partition.key.as_str())
                    .collect()
            })
            .unwrap_or_default();
        for partition in &disk.partitions {
            if !known.contains(&partition.key.as_str()) {
                findings.note(format!(
                    "{} partition {} ({}) is still there",
                    disk.serial, partition.number, partition.key
                ));
            }
        }
    }
}

pub(crate) fn identical_disks(
    before: &Snapshot,
    after: &Snapshot,
    serials: &[String],
    findings: &mut Findings,
) {
    for serial in serials {
        let sum_before = before.disk(serial).and_then(|disk| disk.sha256.as_deref());
        let sum_after = after.disk(serial).and_then(|disk| disk.sha256.as_deref());
        match (sum_before, sum_after) {
            (Some(was), Some(now)) if was == now => {}
            (Some(_), Some(_)) => findings.note(format!("disk {serial} changed")),
            _ => findings.note(format!(
                "disk {serial} wasn't hashed whole before and after"
            )),
        }
    }
}

pub(crate) fn planned_partitions(plan: &PlanBody, disk: &DiskSnapshot, findings: &mut Findings) {
    for planned in &plan.partitions {
        let Some(found) = disk
            .partitions
            .iter()
            .find(|partition| partition.key.eq_ignore_ascii_case(&planned.partuuid))
        else {
            findings.note(format!(
                "the planned partition {} ({}) isn't on the disk",
                planned.number, planned.partuuid
            ));
            continue;
        };
        let what = format!("planned partition {}", planned.number);
        findings.expect_equal(
            &format!("{what} start"),
            &planned.start_bytes,
            &(found.start * disk.sector_bytes),
        );
        findings.expect_equal(
            &format!("{what} size"),
            &planned.size_bytes,
            &(found.size * disk.sector_bytes),
        );
        if planned.role == PartitionRole::Root {
            findings.expect_equal(
                &format!("{what} name"),
                &Some(ROOT_NAME_WHEN_DONE),
                &found.name.as_deref(),
            );
        }
    }
}

struct KeptPartition<'compare> {
    what: &'compare str,
    before: &'compare PartitionSnapshot,
    after: &'compare PartitionSnapshot,
    sector_bytes: u64,
}

impl KeptPartition<'_> {
    fn same_identity(&self, findings: &mut Findings) {
        let what = self.what;
        findings.expect_equal(
            &format!("{what} start"),
            &self.before.start,
            &self.after.start,
        );
        findings.expect_equal(
            &format!("{what} type"),
            &self.before.type_id,
            &self.after.type_id,
        );
        findings.expect_equal(&format!("{what} name"), &self.before.name, &self.after.name);
        findings.expect_equal(
            &format!("{what} attributes"),
            &self.before.attrs,
            &self.after.attrs,
        );
    }

    fn shrunk_to(&self, keeps_bytes: Option<u64>, findings: &mut Findings) {
        self.same_identity(findings);
        if let Some(keeps_bytes) = keeps_bytes {
            let size_bytes = self.after.size * self.sector_bytes;
            findings.expect_equal(
                &format!("{} size after the shrink", self.what),
                &keeps_bytes,
                &size_bytes,
            );
        }
        if self.after.manifest_ok == Some(false) {
            findings.note(format!(
                "{}: its files differ from the fixture's sums",
                self.what
            ));
        }
    }

    fn untouched(&self, esp_may_add: &[String], findings: &mut Findings) {
        self.same_identity(findings);
        findings.expect_equal(
            &format!("{} size", self.what),
            &self.before.size,
            &self.after.size,
        );
        if self.after.manifest_ok == Some(false) {
            findings.note(format!(
                "{}: its files differ from the fixture's sums",
                self.what
            ));
        }
        if self.before.sha256 == self.after.sha256 {
            return;
        }
        match (&self.before.esp_files, &self.after.esp_files) {
            (Some(files_before), Some(files_after)) if !esp_may_add.is_empty() => {
                esp_changes(self.what, files_before, files_after, esp_may_add, findings);
            }
            _ => findings.note(format!("{}: its bytes changed", self.what)),
        }
    }
}

fn esp_changes(
    what: &str,
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    may_add: &[String],
    findings: &mut Findings,
) {
    for (path, sum) in before {
        if after.get(path) != Some(sum) {
            findings.note(format!("{what}: {path} changed or is gone"));
        }
    }
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        if !may_add
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(path))
        {
            findings.note(format!("{what}: {path} was added"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn partition(key: &str, sha256: &str, files: &[(&str, &str)]) -> PartitionSnapshot {
        PartitionSnapshot {
            key: key.to_owned(),
            number: 1,
            node: "/dev/vda1".to_owned(),
            start: 2048,
            size: 204_800,
            type_id: "c12a7328-f81f-11d2-ba4b-00a0c93ec93b".to_owned(),
            name: Some("EFI system partition".to_owned()),
            attrs: None,
            fs: Some("vfat".to_owned()),
            sha256: sha256.to_owned(),
            esp_files: Some(
                files
                    .iter()
                    .map(|(path, sum)| ((*path).to_owned(), (*sum).to_owned()))
                    .collect(),
            ),
            manifest_ok: None,
        }
    }

    fn snapshot(partitions: Vec<PartitionSnapshot>) -> Snapshot {
        Snapshot {
            disks: vec![DiskSnapshot {
                serial: "vmtest-a".to_owned(),
                path: "/dev/vda".to_owned(),
                label: Some("gpt".to_owned()),
                sector_bytes: 512,
                sha256: None,
                partitions,
            }],
            firmware: BTreeMap::new(),
        }
    }

    #[test]
    fn windows_esp_may_gain_only_the_two_named_files() {
        let windows = ("/EFI/Microsoft/Boot/bootmgfw.efi", "aa");
        let before = snapshot(vec![partition("p1", "1", &[windows])]);
        let after = snapshot(vec![partition(
            "p1",
            "2",
            &[
                windows,
                ("/EFI/systemd/systemd-bootx64.efi", "bb"),
                ("/loader/loader.conf", "cc"),
            ],
        )]);
        let may_add = [
            "/EFI/systemd/systemd-bootx64.efi".to_owned(),
            "/loader/loader.conf".to_owned(),
        ];
        let allow = Allowances {
            shrunk: None,
            esp_may_add: &may_add,
        };
        let mut findings = Findings::default();
        kept_partitions(&before, &after, &allow, &mut findings);
        assert!(findings.is_empty(), "{findings:?}");

        let touched = snapshot(vec![partition(
            "p1",
            "3",
            &[("/EFI/Microsoft/Boot/bootmgfw.efi", "zz")],
        )]);
        kept_partitions(&before, &touched, &allow, &mut findings);
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    #[test]
    fn a_partition_left_over_after_remove_is_reported() {
        let before = snapshot(vec![partition("p1", "1", &[])]);
        let after = snapshot(vec![partition("p1", "1", &[]), partition("p2", "9", &[])]);
        let mut findings = Findings::default();
        no_new_partitions(&before, &after, &mut findings);
        assert_eq!(findings.len(), 1);
    }
}
