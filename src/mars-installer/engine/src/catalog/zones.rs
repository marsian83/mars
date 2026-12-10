use std::collections::BTreeMap;
use std::path::Path;

use mars_install_proto::CatalogZone;

use crate::answers::zone_exists;

const UTC: &str = "UTC";
const NO_COUNTRY: &str = "";

#[must_use]
pub(super) fn zones(zone_table: &str, zoneinfo_dir: &Path) -> Vec<CatalogZone> {
    let mut by_id: BTreeMap<&str, &str> = zone_table
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let country_code = columns.next()?;
            let id = columns.nth(1)?;
            Some((id, country_code))
        })
        .collect();
    by_id.insert(UTC, NO_COUNTRY);
    by_id
        .into_iter()
        .filter(|(id, _)| zone_exists(zoneinfo_dir, id))
        .map(|(id, country_code)| CatalogZone {
            id: id.to_owned(),
            country_code: country_code.to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const ZONE_TABLE: &str = "\
# tzdb timezone descriptions
DE\t+5230+01322\tEurope/Berlin\tmost of Germany
AR\t-3436-05827\tAmerica/Argentina/Buenos_Aires\tBuenos Aires (BA, CF)
XX\t+0000+00000\tAtlantis/Capital
";

    #[test]
    fn zones_are_the_table_with_utc_and_only_those_tzdata_ships() {
        let dir = tempfile::tempdir().unwrap();
        for zone in ["Europe/Berlin", "America/Argentina/Buenos_Aires", "UTC"] {
            let path = dir.path().join(zone);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"TZif2\0\0\0").unwrap();
        }
        let zones = zones(ZONE_TABLE, dir.path());
        let listed: Vec<(&str, &str)> = zones
            .iter()
            .map(|zone| (zone.id.as_str(), zone.country_code.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("America/Argentina/Buenos_Aires", "AR"),
                ("Europe/Berlin", "DE"),
                ("UTC", ""),
            ]
        );
    }
}
