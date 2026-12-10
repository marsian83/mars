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
