use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::PlannedShrink;

use super::StepContext;
use super::StepError;
use super::disk_reads::table_now;
use super::sfdisk;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::table::Gpt;
use crate::table::GptEntry;
use crate::table::TableKind;
use crate::table::is_shrink_target;
use crate::table::same_identity;
use crate::table::sectors;

pub(crate) async fn read_gpt<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    effect: &DiskEffect,
) -> Result<Gpt, StepError> {
    let table = table_now(&ctx.disks, disk_path, effect).await?;
    match table.kind {
        TableKind::Gpt(gpt) if !gpt.hybrid_mbr => Ok(gpt),
        _ => Err(StepError::new(ErrorCode::DiskChanged, effect.clone())
            .because(FailureReason::TableChanged)),
    }
}

pub(crate) fn entry_of(gpt: &Gpt, shrink: &PlannedShrink) -> Option<GptEntry> {
    gpt.entries
        .iter()
        .find(|entry| is_shrink_target(entry, shrink))
        .cloned()
}

pub(crate) fn is_as_found(gpt: &Gpt, shrink: &PlannedShrink, sector_bytes: u64) -> bool {
    let Some(entry) = entry_of(gpt, shrink) else {
        return false;
    };
    let starts_as_found = Some(entry.first_lba) == sectors(shrink.start_bytes, sector_bytes);
    let ends_as_found = Some(entry.last_lba + 1) == sectors(shrink.old_end_bytes(), sector_bytes);
    starts_as_found && ends_as_found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableShows {
    AsFound,
    Shrunk,
    Neither,
}

pub(crate) fn shows(gpt: &Gpt, shrink: &PlannedShrink, sector_bytes: u64) -> TableShows {
    if is_as_found(gpt, shrink, sector_bytes) {
        return TableShows::AsFound;
    }
    let Some(entry) = entry_of(gpt, shrink) else {
        return TableShows::Neither;
    };
    let starts_as_found = Some(entry.first_lba) == sectors(shrink.start_bytes, sector_bytes);
    let ends_as_planned = Some(entry.last_lba + 1) == sectors(shrink.new_end_bytes(), sector_bytes);
    if starts_as_found && ends_as_planned {
        TableShows::Shrunk
    } else {
        TableShows::Neither
    }
}

pub(crate) async fn edit<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    disk_path: &str,
    sector_bytes: u64,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let (Some(start), Some(size)) = (
        sectors(shrink.start_bytes, sector_bytes),
        sectors(shrink.new_size_bytes, sector_bytes),
    ) else {
        return Err(StepError::new(ErrorCode::DiskChanged, effect.clone())
            .because(FailureReason::NotOnSectors));
    };
    sfdisk::write_partition(
        &ctx.runner,
        disk_path,
        shrink.partition,
        sfdisk::resize_line(start, size),
        effect,
    )
    .await?;
    sfdisk::tell_kernel(&ctx.runner, disk_path, effect).await?;
    Ok(())
}

pub(crate) fn verify(
    before: &Gpt,
    after: &Gpt,
    shrink: &PlannedShrink,
    sector_bytes: u64,
) -> Result<(), String> {
    let new_end =
        sectors(shrink.new_end_bytes(), sector_bytes).ok_or("the new end is off the sectors")?;
    let old_end =
        sectors(shrink.old_end_bytes(), sector_bytes).ok_or("the old end is off the sectors")?;
    if after.disk_guid != before.disk_guid {
        return Err("the disk's GUID changed".to_owned());
    }
    if after.entries.len() != before.entries.len() {
        return Err("the number of partitions changed".to_owned());
    }
    for was in &before.entries {
        let now = after
            .entries
            .iter()
            .find(|entry| entry.number == was.number)
            .ok_or_else(|| format!("partition {} is gone", was.number))?;
        if was.number != shrink.partition {
            if now != was {
                return Err(format!("partition {} changed", was.number));
            }
            continue;
        }
        if !same_identity(was, now) {
            return Err(format!("partition {} lost its identity", was.number));
        }
        if now.last_lba + 1 != new_end {
            return Err(format!(
                "partition {} does not end where planned",
                was.number
            ));
        }
    }
    let in_freed_room = after
        .entries
        .iter()
        .find(|entry| entry.first_lba < old_end && entry.last_lba + 1 > new_end);
    match in_freed_room {
        Some(entry) => Err(format!("partition {} lies in the freed room", entry.number)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Guid;

    const SECTOR: u64 = 512;
    const MIB_SECTORS: u64 = 2048;

    fn guid(byte: u8) -> Guid {
        Guid::from_disk_bytes([byte; 16])
    }

    fn entry(number: u32, first: u64, last: u64) -> GptEntry {
        GptEntry {
            number,
            type_guid: guid(1),
            unique_guid: guid(u8::try_from(number).unwrap_or(0) + 10),
            first_lba: first,
            last_lba: last,
            attributes: 0,
            name: format!("p{number}"),
        }
    }

    fn gpt(entries: Vec<GptEntry>) -> Gpt {
        Gpt {
            disk_guid: guid(9),
            first_usable_lba: 34,
            last_usable_lba: 100 * MIB_SECTORS,
            entries,
            hybrid_mbr: false,
        }
    }

    fn shrink() -> PlannedShrink {
        PlannedShrink {
            partition: 2,
            partuuid: guid(12).to_string(),
            path: "/dev/vda2".to_owned(),
            fs: mars_install_proto::ShrinkFs::Ntfs,
            start_bytes: 10 * MIB_SECTORS * SECTOR,
            old_size_bytes: 40 * MIB_SECTORS * SECTOR,
            new_fs_bytes: 20 * MIB_SECTORS * SECTOR - 4096,
            new_size_bytes: 20 * MIB_SECTORS * SECTOR,
            checked_superblock: None,
        }
    }

    fn table(second_last: u64) -> Gpt {
        gpt(vec![
            entry(1, MIB_SECTORS, 10 * MIB_SECTORS - 1),
            entry(2, 10 * MIB_SECTORS, second_last),
            entry(3, 60 * MIB_SECTORS, 70 * MIB_SECTORS - 1),
        ])
    }

    #[test]
    fn only_the_partition_as_the_plan_found_it_is_shrunk() {
        assert!(is_as_found(&table(50 * MIB_SECTORS - 1), &shrink(), SECTOR));
        assert!(!is_as_found(
            &table(30 * MIB_SECTORS - 1),
            &shrink(),
            SECTOR
        ));
        assert!(!is_as_found(
            &table(35 * MIB_SECTORS - 1),
            &shrink(),
            SECTOR
        ));
    }

    #[test]
    fn the_table_shows_the_partition_as_found_shrunk_or_neither() {
        assert_eq!(
            shows(&table(50 * MIB_SECTORS - 1), &shrink(), SECTOR),
            TableShows::AsFound
        );
        assert_eq!(
            shows(&table(30 * MIB_SECTORS - 1), &shrink(), SECTOR),
            TableShows::Shrunk
        );
        assert_eq!(
            shows(&table(35 * MIB_SECTORS - 1), &shrink(), SECTOR),
            TableShows::Neither
        );
    }

    #[test]
    fn a_partition_in_the_freed_room_fails_the_verify() {
        let overlapping = entry(4, 35 * MIB_SECTORS, 40 * MIB_SECTORS - 1);
        let mut before = table(50 * MIB_SECTORS - 1);
        before.entries.push(overlapping.clone());
        let mut after = table(30 * MIB_SECTORS - 1);
        after.entries.push(overlapping);
        assert!(verify(&before, &after, &shrink(), SECTOR).is_err());
    }

    #[test]
    fn a_changed_partuuid_fails_the_verify() {
        let before = table(50 * MIB_SECTORS - 1);
        let mut after = table(30 * MIB_SECTORS - 1);
        assert_eq!(verify(&before, &after, &shrink(), SECTOR), Ok(()));
        after.entries[1].unique_guid = guid(77);
        assert!(verify(&before, &after, &shrink(), SECTOR).is_err());
    }

    #[test]
    fn a_changed_type_or_neighbour_fails_the_verify() {
        let before = table(50 * MIB_SECTORS - 1);
        let mut retyped = table(30 * MIB_SECTORS - 1);
        retyped.entries[1].type_guid = guid(5);
        assert!(verify(&before, &retyped, &shrink(), SECTOR).is_err());
        let mut moved = table(30 * MIB_SECTORS - 1);
        moved.entries[2].first_lba += 1;
        assert!(verify(&before, &moved, &shrink(), SECTOR).is_err());
    }

    #[test]
    fn a_wrong_end_fails_the_verify() {
        let before = table(50 * MIB_SECTORS - 1);
        let after = table(31 * MIB_SECTORS - 1);
        assert!(verify(&before, &after, &shrink(), SECTOR).is_err());
    }
}
