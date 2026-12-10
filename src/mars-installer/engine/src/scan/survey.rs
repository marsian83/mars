use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;

use mars_efi::FirmwareSnapshot;
use mars_install_proto::Contents;
use mars_install_proto::NamedSystem;
use mars_install_proto::Refusal;
use mars_install_proto::Region;
use mars_install_proto::SystemKind;

use super::BesideView;
use super::Scan;
use super::ScanError;
use super::ScannedDisk;
use super::SystemView;
use super::linux_fs;
use super::linux_fs::BtrfsSuper;
use super::linux_fs::ExtSuper;
use super::lsblk;
use super::neighbour;
use super::neighbour::RootFacts;
use super::ntfs;
use super::ntfs::NtfsFacts;
use super::part_kinds;
use super::part_kinds::PartKind;
use super::power::PowerRefusal;
use super::power::mains_power;
use super::windows_esp;
use super::windows_esp::EspFacts;
use crate::runner::Runner;
use crate::steps::DiskReads;
use crate::table::Gpt;
use crate::table::PartitionTable;
use crate::table::TableKind;
use crate::units::MIB;
use std::sync::Arc;

const MIN_REGION_BYTES: u64 = 1024 * MIB;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TableFacts {
    Gpt { hybrid: bool },
    Damaged,
    Mbr,
    Nothing,
    Unreadable,
}

#[derive(Debug, Clone)]
pub(crate) struct PartFacts {
    pub(crate) number: u32,
    pub(crate) path: String,
    pub(crate) start_bytes: u64,
    pub(crate) size_bytes: u64,
    pub(crate) partuuid: String,
    pub(crate) name: String,
    pub(crate) kind: PartKind,
    pub(crate) contents: Contents,
    pub(crate) ntfs: Option<NtfsFacts>,
    pub(crate) ext: Option<Result<ExtSuper, Refusal>>,
    pub(crate) btrfs: Option<Result<BtrfsSuper, Refusal>>,
    #[expect(
        clippy::option_option,
        reason = "none is not probed, some(none) is probed but the log state could not be read"
    )]
    pub(crate) xfs_clean: Option<Option<bool>>,
    pub(crate) root: Option<RootFacts>,
}

#[derive(Debug, Clone)]
pub(crate) struct DiskSurvey {
    pub(crate) table: TableFacts,
    pub(crate) parts: Vec<PartFacts>,
    pub(crate) regions: Vec<Region>,
    pub(crate) last_usable_end: u64,
    pub(crate) disk_guid: String,
    pub(crate) windows_esp: Option<EspFacts>,
    pub(crate) neighbours: Vec<(u32, NamedSystem)>,
    pub(crate) hibernate_location_set: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Survey {
    pub(crate) disks: Vec<DiskSurvey>,
    pub(crate) nvram_ok: bool,
    pub(crate) power: Result<(), PowerRefusal>,
    pub(crate) seen_ids: HashSet<String>,
    pub(crate) btrfs_fsids: HashMap<String, usize>,
    pub(crate) beside: BesideView,
}

pub(crate) struct SurveyInputs<'inputs> {
    pub(crate) snapshot: Option<&'inputs FirmwareSnapshot>,
    pub(crate) nvram_ok: bool,
    pub(crate) hibernate_location_set: bool,
    pub(crate) disks: &'inputs Arc<dyn DiskReads>,
    pub(crate) power_supplies: &'inputs Path,
    pub(crate) work_dir: &'inputs Path,
    pub(crate) system: &'inputs SystemView,
    pub(crate) beside: &'inputs BesideView,
}

pub(crate) async fn survey_machine<R: Runner>(
    runner: &R,
    scan: &Scan,
    inputs: &SurveyInputs<'_>,
) -> Result<Survey, ScanError> {
    let tree = lsblk::block_tree(runner).await?;
    let mut disks = Vec::new();
    let mut seen_ids = HashSet::new();
    for scanned in &scan.disks {
        let surveyed = survey_disk(runner, scanned, inputs).await;
        seen_ids.extend(
            surveyed
                .parts
                .iter()
                .map(|part| normalised_id(&part.partuuid)),
        );
        disks.push(surveyed);
    }
    for node in &tree {
        for child in node.descendants() {
            if let Some(uuid) = &child.uuid {
                seen_ids.insert(normalised_id(uuid));
            }
        }
    }
    let mut btrfs_fsids: HashMap<String, usize> = HashMap::new();
    for part in disks.iter().flat_map(|disk| &disk.parts) {
        if let Some(Ok(btrfs)) = &part.btrfs {
            *btrfs_fsids.entry(btrfs.fsid.clone()).or_default() += 1;
        }
    }
    Ok(Survey {
        disks,
        nvram_ok: inputs.nvram_ok,
        power: mains_power(inputs.power_supplies),
        seen_ids,
        btrfs_fsids,
        beside: inputs.beside.clone(),
    })
}

pub(crate) fn normalised_id(id: &str) -> String {
    id.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

async fn survey_disk<R: Runner>(
    runner: &R,
    scanned: &ScannedDisk,
    inputs: &SurveyInputs<'_>,
) -> DiskSurvey {
    let mut survey = DiskSurvey {
        table: TableFacts::Unreadable,
        parts: Vec::new(),
        regions: Vec::new(),
        last_usable_end: 0,
        disk_guid: String::new(),
        windows_esp: None,
        neighbours: Vec::new(),
        hibernate_location_set: inputs.hibernate_location_set,
    };
    let reading = Arc::clone(inputs.disks);
    let path = scanned.view.path.clone();
    let table = tokio::task::spawn_blocking(move || reading.table(&path)).await;
    let Ok(Ok(table)) = table else {
        return survey;
    };
    survey.table = table_facts(&table);
    let TableKind::Gpt(gpt) = &table.kind else {
        return survey;
    };
    let sector = scanned.view.logical_sector_bytes;
    let Some(parts) = parts_of(gpt, scanned, sector) else {
        survey.table = TableFacts::Unreadable;
        return survey;
    };
    survey.parts = parts;
    survey.disk_guid = gpt.disk_guid.to_string();
    survey.last_usable_end = (gpt.last_usable_lba + 1) * sector;
    survey.regions = free_regions(gpt, sector);
    fill_facts(runner, &mut survey, inputs).await;
    survey
}

fn table_facts(table: &PartitionTable) -> TableFacts {
    match &table.kind {
        TableKind::Gpt(gpt) => TableFacts::Gpt {
            hybrid: gpt.hybrid_mbr,
        },
        TableKind::DamagedGpt(_) => TableFacts::Damaged,
        TableKind::Mbr(_) => TableFacts::Mbr,
        TableKind::Nothing => TableFacts::Nothing,
    }
}

fn parts_of(gpt: &Gpt, scanned: &ScannedDisk, sector: u64) -> Option<Vec<PartFacts>> {
    let mut parts = Vec::new();
    for entry in &gpt.entries {
        let view = scanned
            .view
            .partitions
            .iter()
            .find(|view| view.number == Some(entry.number))?;
        let type_guid = entry.type_guid.to_string();
        parts.push(PartFacts {
            number: entry.number,
            path: view.path.clone(),
            start_bytes: entry.first_lba * sector,
            size_bytes: (entry.last_lba - entry.first_lba + 1) * sector,
            kind: part_kinds::classify(&type_guid, entry.attributes),
            partuuid: entry.unique_guid.to_string(),
            name: entry.name.clone(),
            contents: view.contents.clone(),
            ntfs: None,
            ext: None,
            btrfs: None,
            xfs_clean: None,
            root: None,
        });
    }
    parts.sort_by_key(|part| part.start_bytes);
    Some(parts)
}

fn free_regions(gpt: &Gpt, sector: u64) -> Vec<Region> {
    let mut taken: Vec<(u64, u64)> = gpt
        .entries
        .iter()
        .map(|entry| (entry.first_lba * sector, (entry.last_lba + 1) * sector))
        .collect();
    taken.sort_unstable();
    let mut regions = Vec::new();
    let mut cursor = gpt.first_usable_lba * sector;
    let end = (gpt.last_usable_lba + 1) * sector;
    for (start, stop) in taken.into_iter().chain([(end, end)]) {
        let from = cursor.div_ceil(MIB) * MIB;
        let to = start.min(end) / MIB * MIB;
        if to > from && to - from >= MIN_REGION_BYTES {
            regions.push(Region {
                start_bytes: from,
                size_bytes: to - from,
            });
        }
        cursor = cursor.max(stop);
    }
    regions
}

async fn fill_facts<R: Runner>(runner: &R, survey: &mut DiskSurvey, inputs: &SurveyInputs<'_>) {
    for part in &mut survey.parts {
        read_partition(runner, part, inputs).await;
    }
    let boot_managers = inputs.snapshot.map(windows_esp::boot_manager_esps);
    let named: Vec<&PartFacts> = survey
        .parts
        .iter()
        .filter(|part| {
            part.kind == PartKind::Esp
                && boot_managers
                    .as_ref()
                    .is_some_and(|set| set.contains(&part.partuuid))
        })
        .collect();
    if let [esp] = named.as_slice() {
        let facts = windows_esp::read_esp(runner, &esp.path, &esp.partuuid).await;
        survey.windows_esp = Some(facts);
    }
    survey.neighbours = name_neighbours(survey);
}

async fn read_partition<R: Runner>(runner: &R, part: &mut PartFacts, inputs: &SurveyInputs<'_>) {
    let Contents::Filesystem { fs, .. } = part.contents.clone() else {
        return;
    };
    match fs.as_str() {
        "ntfs" => part.ntfs = Some(ntfs::read_ntfs_facts(runner, &part.path).await),
        "ext2" | "ext3" | "ext4" => {
            part.ext = Some(linux_fs::read_ext_super(runner, &part.path).await);
        }
        "btrfs" => part.btrfs = Some(linux_fs::read_btrfs_super(runner, &part.path).await),
        "xfs" => part.xfs_clean = Some(linux_fs::xfs_log_is_clean(runner, &part.path).await),
        _ => {}
    }
    if neighbour::mount_options(&fs).is_some() {
        part.root =
            neighbour::read_root(runner, inputs.system, inputs.work_dir, &part.path, &fs).await;
    }
}

fn name_neighbours(survey: &DiskSurvey) -> Vec<(u32, NamedSystem)> {
    let mut named = Vec::new();
    let windows = survey
        .windows_esp
        .as_ref()
        .is_some_and(|esp| esp.has_windows);
    if windows
        && let Some(part) = survey
            .parts
            .iter()
            .filter(|part| part.kind == PartKind::WindowsData && part.ntfs.is_some())
            .max_by_key(|part| part.size_bytes)
    {
        named.push((
            part.number,
            NamedSystem {
                kind: SystemKind::Windows,
                name: "Windows".to_owned(),
            },
        ));
    }
    for part in &survey.parts {
        if let Some(RootFacts {
            name: Some(name), ..
        }) = &part.root
        {
            named.push((
                part.number,
                NamedSystem {
                    kind: SystemKind::Linux,
                    name: name.clone(),
                },
            ));
        }
    }
    named
}

impl DiskSurvey {
    pub(crate) fn part(&self, number: u32) -> Option<&PartFacts> {
        self.parts.iter().find(|part| part.number == number)
    }
}
