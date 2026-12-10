use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;

use super::GptEntry;

pub const NO_AUTO_BIT_NUMBER: u32 = 63;
pub const NO_AUTO_BIT: u64 = 1 << NO_AUTO_BIT_NUMBER;

#[must_use]
pub fn no_auto_sfdisk_attribute() -> String {
    format!("GUID:{NO_AUTO_BIT_NUMBER}")
}

fn planned_attributes(planned: &PlannedPartition) -> u64 {
    if planned.no_auto { NO_AUTO_BIT } else { 0 }
}

#[must_use]
pub fn sectors(bytes: u64, sector_bytes: u64) -> Option<u64> {
    bytes
        .is_multiple_of(sector_bytes)
        .then(|| bytes / sector_bytes)
}

#[must_use]
pub fn matches_planned(entry: &GptEntry, planned: &PlannedPartition, sector_bytes: u64) -> bool {
    let start_bytes = entry.first_lba.checked_mul(sector_bytes);
    let size_bytes = entry
        .last_lba
        .checked_sub(entry.first_lba)
        .and_then(|span| span.checked_add(1))
        .and_then(|sectors| sectors.checked_mul(sector_bytes));
    entry.number == planned.number
        && start_bytes == Some(planned.start_bytes)
        && size_bytes == Some(planned.size_bytes)
        && entry.type_guid.matches_text(&planned.type_guid)
        && entry.unique_guid.matches_text(&planned.partuuid)
        && entry.name == planned.name
        && entry.attributes == planned_attributes(planned)
}

#[must_use]
pub fn is_shrink_target(entry: &GptEntry, shrink: &PlannedShrink) -> bool {
    entry.number == shrink.partition && entry.unique_guid.matches_text(&shrink.partuuid)
}

#[must_use]
pub fn same_identity(was: &GptEntry, now: &GptEntry) -> bool {
    now.type_guid == was.type_guid
        && now.unique_guid == was.unique_guid
        && now.name == was.name
        && now.attributes == was.attributes
        && now.first_lba == was.first_lba
}

#[must_use]
pub fn shrunk_as_planned(
    was: &GptEntry,
    now: &GptEntry,
    shrink: &PlannedShrink,
    sector_bytes: u64,
) -> bool {
    let end_bytes = now
        .last_lba
        .checked_add(1)
        .and_then(|end| end.checked_mul(sector_bytes));
    same_identity(was, now) && end_bytes == Some(shrink.new_end_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sfdisk_attribute_names_the_same_bit() {
        assert_eq!(no_auto_sfdisk_attribute(), "GUID:63");
        assert_eq!(NO_AUTO_BIT, 1 << 63);
    }
}
