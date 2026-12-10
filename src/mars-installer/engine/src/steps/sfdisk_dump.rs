use mars_install_proto::PlannedPartition;
use serde::Deserialize;

use super::partition::sectors;

const GPT_LABEL: &str = "gpt";
pub(crate) const NO_AUTO_ATTRIBUTE: &str = "GUID:63";

#[derive(Debug, Deserialize)]
pub(crate) struct SfdiskTable {
    label: String,
    #[serde(default)]
    partitions: Vec<SfdiskPartition>,
}

#[derive(Debug, Deserialize)]
struct SfdiskPartition {
    start: u64,
    size: u64,
    #[serde(rename = "type")]
    type_guid: String,
    uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    attrs: Option<String>,
}

#[derive(Deserialize)]
struct SfdiskDump {
    partitiontable: SfdiskTable,
}

impl SfdiskTable {
    pub(crate) fn parse(json: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice::<SfdiskDump>(json).map(|dump| dump.partitiontable)
    }

    pub(crate) fn lists_extents(&self, mut wanted: Vec<(u64, u64)>) -> bool {
        let mut listed: Vec<(u64, u64)> = self
            .partitions
            .iter()
            .map(|partition| (partition.start, partition.size))
            .collect();
        listed.sort_unstable();
        wanted.sort_unstable();
        self.label == GPT_LABEL && listed == wanted
    }

    pub(crate) fn is_exactly(&self, planned: &[PlannedPartition], sector_bytes: u64) -> bool {
        self.label == GPT_LABEL
            && self.partitions.len() == planned.len()
            && self
                .partitions
                .iter()
                .zip(planned)
                .all(|(listed, planned)| listed.is(planned, sector_bytes))
    }
}

impl SfdiskPartition {
    fn is(&self, planned: &PlannedPartition, sector_bytes: u64) -> bool {
        let attributes = planned.no_auto.then_some(NO_AUTO_ATTRIBUTE);
        Some(self.start) == sectors(planned.start_bytes, sector_bytes)
            && Some(self.size) == sectors(planned.size_bytes, sector_bytes)
            && self.type_guid.eq_ignore_ascii_case(&planned.type_guid)
            && self.uuid.eq_ignore_ascii_case(&planned.partuuid)
            && self.name == planned.name
            && self.attrs.as_deref() == attributes
    }
}
