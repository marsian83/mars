use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;

use super::layout::InstalledDisk;
use crate::table::GptEntry;
use crate::table::PartitionTable;
use crate::table::TableKind;

const NO_AUTO_ATTRIBUTE: u64 = 1 << 63;

pub fn table_is_planned(table: &PartitionTable, disk: &InstalledDisk) -> Result<(), String> {
    let TableKind::Gpt(gpt) = &table.kind else {
        return Err("the disk holds no clean GPT".to_owned());
    };
    let planned = [&disk.boot, &disk.root];
    let expected_count = disk.kept.len() + planned.len();
    if gpt.entries.len() != expected_count {
        return Err(format!(
            "the table has {} partitions, the plan {expected_count}",
            gpt.entries.len(),
        ));
    }
    for partition in planned {
        let entry = entry_numbered(&gpt.entries, partition.number)?;
        if !entry_is_planned(entry, partition, disk.logical_sector_bytes) {
            return Err(format!(
                "partition {} differs from the plan",
                partition.number
            ));
        }
    }
    for was in &disk.kept {
        let now = entry_numbered(&gpt.entries, was.number)?;
        let shrunk = disk
            .shrink
            .as_ref()
            .filter(|shrink| is_the_shrunk_entry(was, shrink));
        let kept_as_planned = match shrunk {
            Some(shrink) => shrunk_as_planned(was, now, shrink, disk.logical_sector_bytes),
            None => now == was,
        };
        if !kept_as_planned {
            return Err(format!(
                "partition {} is not as it was before the install",
                was.number
            ));
        }
    }
    Ok(())
}

fn entry_numbered(entries: &[GptEntry], number: u32) -> Result<&GptEntry, String> {
    entries
        .iter()
        .find(|entry| entry.number == number)
        .ok_or_else(|| format!("partition {number} is missing"))
}

fn is_the_shrunk_entry(entry: &GptEntry, shrink: &PlannedShrink) -> bool {
    entry.number == shrink.partition
        && entry
            .unique_guid
            .to_string()
            .eq_ignore_ascii_case(&shrink.partuuid)
}

fn shrunk_as_planned(
    was: &GptEntry,
    now: &GptEntry,
    shrink: &PlannedShrink,
    sector_bytes: u64,
) -> bool {
    let end_bytes = now
        .last_lba
        .checked_add(1)
        .and_then(|end| end.checked_mul(sector_bytes));
    now.unique_guid == was.unique_guid
        && now.type_guid == was.type_guid
        && now.first_lba == was.first_lba
        && now.name == was.name
        && now.attributes == was.attributes
        && end_bytes == Some(shrink.new_end_bytes())
}

fn entry_is_planned(entry: &GptEntry, planned: &PlannedPartition, sector_bytes: u64) -> bool {
    let start_bytes = entry.first_lba.checked_mul(sector_bytes);
    let size_bytes = entry
        .last_lba
        .checked_sub(entry.first_lba)
        .and_then(|span| span.checked_add(1))
        .and_then(|sectors| sectors.checked_mul(sector_bytes));
    start_bytes == Some(planned.start_bytes)
        && size_bytes == Some(planned.size_bytes)
        && entry
            .type_guid
            .to_string()
            .eq_ignore_ascii_case(&planned.type_guid)
        && entry
            .unique_guid
            .to_string()
            .eq_ignore_ascii_case(&planned.partuuid)
        && entry.name == planned.name
        && entry.attributes == planned_attributes(planned)
}

fn planned_attributes(planned: &PlannedPartition) -> u64 {
    if planned.no_auto {
        NO_AUTO_ATTRIBUTE
    } else {
        0
    }
}

#[must_use]
pub fn root_is_named(table: &PartitionTable, disk: &InstalledDisk, name: &str) -> bool {
    let TableKind::Gpt(gpt) = &table.kind else {
        return false;
    };
    gpt.entries.iter().any(|entry| {
        entry.number == disk.root.number
            && entry
                .unique_guid
                .to_string()
                .eq_ignore_ascii_case(&disk.root.partuuid)
            && entry.name == name
    })
}

#[cfg(test)]
mod tests {
    use mars_install_proto::PartitionRole;
    use mars_install_proto::ShrinkFs;

    use super::*;
    use crate::steps::target::Encryption;
    use crate::steps::target::EspPlace;
    use crate::table::Gpt;
    use crate::table::Guid;

    const SECTOR: u64 = 512;
    const WINDOWS_END_BEFORE: u64 = 3_999_999;
    const WINDOWS_END_AFTER: u64 = 1_999_999;

    fn entry(number: u32, first_lba: u64, last_lba: u64) -> GptEntry {
        let id = u8::try_from(number).expect("test partitions are numbered below 256");
        GptEntry {
            number,
            type_guid: Guid::from_disk_bytes([id.wrapping_add(100); 16]),
            unique_guid: Guid::from_disk_bytes([id; 16]),
            first_lba,
            last_lba,
            attributes: 0,
            name: format!("partition {number}"),
        }
    }

    fn planned(entry: &GptEntry, role: PartitionRole) -> PlannedPartition {
        PlannedPartition {
            number: entry.number,
            role,
            start_bytes: entry.first_lba * SECTOR,
            size_bytes: (entry.last_lba - entry.first_lba + 1) * SECTOR,
            type_guid: entry.type_guid.to_string(),
            name: entry.name.clone(),
            partuuid: entry.unique_guid.to_string(),
            no_auto: false,
        }
    }

    fn windows_esp() -> GptEntry {
        entry(1, 2048, 206_847)
    }

    fn windows(last_lba: u64) -> GptEntry {
        entry(2, 206_848, last_lba)
    }

    fn mars_boot() -> GptEntry {
        entry(3, 2_000_000, 4_097_151)
    }

    fn mars_root() -> GptEntry {
        entry(4, 4_097_152, 9_999_999)
    }

    fn shrink_of_windows() -> PlannedShrink {
        let was = windows(WINDOWS_END_BEFORE);
        let start_bytes = was.first_lba * SECTOR;
        let new_size_bytes = (WINDOWS_END_AFTER + 1) * SECTOR - start_bytes;
        PlannedShrink {
            partition: was.number,
            partuuid: was.unique_guid.to_string(),
            path: "/dev/vda2".to_owned(),
            fs: ShrinkFs::Ntfs,
            start_bytes,
            old_size_bytes: (WINDOWS_END_BEFORE + 1) * SECTOR - start_bytes,
            new_fs_bytes: new_size_bytes,
            new_size_bytes,
            checked_superblock: None,
        }
    }

    fn disk(shrink: Option<PlannedShrink>) -> InstalledDisk {
        InstalledDisk {
            disk_path: "/dev/vda".to_owned(),
            logical_sector_bytes: SECTOR,
            boot: planned(&mars_boot(), PartitionRole::Xbootldr),
            root: planned(&mars_root(), PartitionRole::Root),
            encryption: Encryption::Off,
            esp: EspPlace::Windows {
                partuuid: windows_esp().unique_guid.to_string(),
            },
            kept: vec![windows_esp(), windows(WINDOWS_END_BEFORE)],
            shrink,
        }
    }

    fn table(entries: Vec<GptEntry>) -> PartitionTable {
        PartitionTable {
            kind: TableKind::Gpt(Gpt {
                disk_guid: Guid::from_disk_bytes([9; 16]),
                first_usable_lba: 34,
                last_usable_lba: 10_000_000,
                entries,
                hybrid_mbr: false,
            }),
            sha256: [0; 32],
        }
    }

    fn shrunk_table() -> Vec<GptEntry> {
        vec![
            windows_esp(),
            windows(WINDOWS_END_AFTER),
            mars_boot(),
            mars_root(),
        ]
    }

    #[test]
    fn a_shrink_that_ended_where_planned_beside_untouched_partitions_passes() {
        let result = table_is_planned(&table(shrunk_table()), &disk(Some(shrink_of_windows())));
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn the_shrunk_partition_must_end_exactly_where_the_plan_said() {
        let mut entries = shrunk_table();
        entries[1].last_lba = WINDOWS_END_AFTER + 2048;
        let result = table_is_planned(&table(entries), &disk(Some(shrink_of_windows())));
        assert!(result.is_err_and(|error| error.contains("partition 2")));
    }

    #[test]
    fn the_shrunk_partition_keeps_its_start_type_name_and_id() {
        let changes: [fn(&mut GptEntry); 4] = [
            |entry| entry.first_lba += 8,
            |entry| entry.type_guid = Guid::from_disk_bytes([7; 16]),
            |entry| entry.name = "renamed".to_owned(),
            |entry| entry.attributes = 1,
        ];
        for change in changes {
            let mut entries = shrunk_table();
            change(&mut entries[1]);
            let result = table_is_planned(&table(entries), &disk(Some(shrink_of_windows())));
            assert!(result.is_err());
        }
    }

    #[test]
    fn a_kept_partition_that_moved_or_changed_fails() {
        let changes: [fn(&mut GptEntry); 3] = [
            |entry| entry.first_lba += 1,
            |entry| entry.last_lba -= 1,
            |entry| entry.unique_guid = Guid::from_disk_bytes([8; 16]),
        ];
        for change in changes {
            let mut entries = shrunk_table();
            change(&mut entries[0]);
            let result = table_is_planned(&table(entries), &disk(Some(shrink_of_windows())));
            assert!(result.is_err_and(|error| error.contains("partition 1")));
        }
    }

    #[test]
    fn without_a_planned_shrink_every_kept_partition_stays_as_it_was() {
        let appended = vec![
            windows_esp(),
            windows(WINDOWS_END_BEFORE),
            entry(3, 4_000_000, 6_097_151),
            entry(4, 6_097_152, 9_999_999),
        ];
        let mut free_space = disk(None);
        free_space.boot = planned(&appended[2], PartitionRole::Xbootldr);
        free_space.root = planned(&appended[3], PartitionRole::Root);
        assert_eq!(
            table_is_planned(&table(appended.clone()), &free_space),
            Ok(())
        );
        let mut shrunk_anyway = appended;
        shrunk_anyway[1].last_lba = WINDOWS_END_AFTER;
        assert!(table_is_planned(&table(shrunk_anyway), &free_space).is_err());
    }

    #[test]
    fn an_extra_or_missing_partition_fails() {
        let mut extra = shrunk_table();
        extra.push(entry(5, 9_999_000, 9_999_999));
        let planned_disk = disk(Some(shrink_of_windows()));
        assert!(table_is_planned(&table(extra), &planned_disk).is_err());
        let mut missing = shrunk_table();
        missing.remove(0);
        missing.push(entry(5, 2048, 206_847));
        assert!(
            table_is_planned(&table(missing), &planned_disk)
                .is_err_and(|error| error.contains("partition 1 is missing"))
        );
    }

    #[test]
    fn a_planned_partition_that_differs_fails() {
        let mut entries = shrunk_table();
        entries[3].name = "not ours".to_owned();
        let result = table_is_planned(&table(entries), &disk(Some(shrink_of_windows())));
        assert!(result.is_err_and(|error| error.contains("partition 4")));
    }
}
