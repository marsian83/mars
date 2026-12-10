use mars_install_proto::PlannedPartition;

use super::layout::InstalledDisk;
use crate::table::GptEntry;
use crate::table::PartitionTable;
use crate::table::TableKind;

const NO_AUTO_ATTRIBUTE: u64 = 1 << 63;

pub fn table_is_planned(table: &PartitionTable, disk: &InstalledDisk) -> Result<(), String> {
    let TableKind::Gpt(gpt) = &table.kind else {
        return Err("the disk holds no clean GPT".to_owned());
    };
    let planned = [&disk.esp, &disk.root];
    if gpt.entries.len() != planned.len() {
        return Err(format!(
            "the table has {} partitions, the plan {}",
            gpt.entries.len(),
            planned.len()
        ));
    }
    for partition in planned {
        let Some(entry) = gpt
            .entries
            .iter()
            .find(|entry| entry.number == partition.number)
        else {
            return Err(format!("partition {} is missing", partition.number));
        };
        if !entry_is_planned(entry, partition, disk.logical_sector_bytes) {
            return Err(format!(
                "partition {} differs from the plan",
                partition.number
            ));
        }
    }
    Ok(())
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
