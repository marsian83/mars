use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::Mutex;

use mars_efi::BootNumber;
use mars_efi::DirStore;
use mars_efi::Guid as EfiGuid;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::encode_boot_numbers;
use mars_install_proto::Availability;
use mars_install_proto::BesideKind;
use mars_install_proto::BesideOption;
use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::Refusal;
use mars_installd::devices::FakeDevices;
use mars_installd::plan::BesideState;
use mars_installd::plan::Fingerprint;
use mars_installd::plan::FingerprintError;
use mars_installd::plan::PartitionExtent;
use mars_installd::plan::TableSeen;
use mars_installd::plan::plan_now;
use mars_installd::plan::scan_machine;
use mars_installd::runner::FakeRunner;
use mars_installd::scan::DeviceNumber;
use mars_installd::scan::Scan;
use mars_installd::scan::ScannedDisk;
use mars_installd::scan::SystemView;
use mars_installd::state::PlanRefusal;
use mars_installd::state::PlanRequest;
use mars_installd::steps::DiskReads;
use mars_installd::steps::InhibitRefused;
use mars_installd::steps::Inhibiting;
use mars_installd::steps::Inhibitors;
use mars_installd::steps::StepContext;
use mars_installd::table::Gpt;
use mars_installd::table::GptDamage;
use mars_installd::table::GptEntry;
use mars_installd::table::Guid;
use mars_installd::table::PartitionTable;
use mars_installd::table::TableKind;
use mars_installd::units;
use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;

pub(crate) const MIB: u64 = 1024 * 1024;
pub(crate) const GIB: u64 = 1024 * MIB;
pub(crate) const SECTOR: u64 = 512;
pub(crate) const BTRFS_DEVID: u64 = 3;

pub(crate) const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub(crate) const MSR_TYPE: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
pub(crate) const WINDOWS_TYPE: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
pub(crate) const RECOVERY_TYPE: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";
pub(crate) const LINUX_TYPE: &str = "0fc63daf-8483-4772-9e79-be8d7ca6a2e4";
pub(crate) const SWAP_TYPE: &str = "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f";
pub(crate) const LUKS_TYPE: &str = "ca7d7ccb-63ed-4c53-861c-1742536059cc";
pub(crate) const LVM_TYPE: &str = "e6d6d379-f507-44c2-a23c-238f2a3df928";
pub(crate) const LDM_TYPE: &str = "af9b60a0-1431-4f62-bc68-3311714a69ad";
pub(crate) const XBOOTLDR_TYPE: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";
pub(crate) const ROOT_TYPE: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";

pub(crate) const VFAT: &str = "TYPE=vfat\nUSAGE=filesystem\nLABEL=SYSTEM\n";
pub(crate) const NTFS: &str = "TYPE=ntfs\nUSAGE=filesystem\nLABEL=Windows\n";
pub(crate) const EXT4: &str = "TYPE=ext4\nUSAGE=filesystem\n";
pub(crate) const BTRFS: &str = "TYPE=btrfs\nUSAGE=filesystem\n";
pub(crate) const XFS: &str = "TYPE=xfs\nUSAGE=filesystem\n";
pub(crate) const F2FS: &str = "TYPE=f2fs\nUSAGE=filesystem\n";
pub(crate) const LUKS: &str = "TYPE=crypto_LUKS\nUSAGE=crypto\n";
pub(crate) const LVM: &str = "TYPE=LVM2_member\nUSAGE=raid\n";
pub(crate) const BITLOCKER: &str = "TYPE=BitLocker\nUSAGE=crypto\n";
pub(crate) const SWAP: &str = "TYPE=swap\nUSAGE=other\n";
pub(crate) const SWAP_HIBERNATED: &str = "TYPE=swsuspend\nUSAGE=other\n";
pub(crate) const NOTHING: &str = "";

const LSBLK: &str = "/usr/bin/lsblk --json --bytes --tree -o NAME,KNAME,PATH,TYPE,SIZE,START,RO,RM,TRAN,MODEL,SERIAL,WWN,LOG-SEC,PHY-SEC,PARTN,UUID,LABEL,MOUNTPOINTS,MAJ:MIN,DISK-SEQ";
const BOOT_MANAGER: &str = "Windows Boot Manager";
const BOOT_MANAGER_LOADER: &str = "\\EFI\\Microsoft\\Boot\\bootmgfw.efi";

pub(crate) type Ctx = StepContext<FakeRunner, FakeDevices>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableChoice {
    Gpt,
    Hybrid,
    Damaged,
    Mbr,
    Nothing,
}

#[derive(Debug, Clone)]
pub(crate) struct PartSpec {
    pub(crate) number: u32,
    pub(crate) start: u64,
    pub(crate) size: u64,
    pub(crate) type_guid: &'static str,
    pub(crate) name: &'static str,
    pub(crate) blkid: String,
    pub(crate) attributes: u64,
    pub(crate) fs_uuid: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct DiskSpec {
    pub(crate) path: String,
    pub(crate) serial: String,
    pub(crate) size: u64,
    pub(crate) sequence: u64,
    pub(crate) parts: Vec<PartSpec>,
    pub(crate) table: TableChoice,
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
pub(crate) fn part(
    number: u32,
    start_mib: u64,
    size_mib: u64,
    type_guid: &'static str,
    name: &'static str,
    blkid: &str,
) -> PartSpec {
    PartSpec {
        number,
        start: start_mib * MIB,
        size: size_mib * MIB,
        type_guid,
        name,
        blkid: blkid.to_owned(),
        attributes: 0,
        fs_uuid: None,
    }
}

pub(crate) fn disk(path: &str, size_mib: u64, parts: Vec<PartSpec>) -> DiskSpec {
    let leaf = path.trim_start_matches("/dev/");
    DiskSpec {
        path: path.to_owned(),
        serial: format!("SER-{leaf}"),
        size: size_mib * MIB,
        sequence: 10,
        parts,
        table: TableChoice::Gpt,
    }
}

pub(crate) fn windows_disk(size_mib: u64, c_mib: u64, recovery: bool) -> DiskSpec {
    let mut parts = vec![
        part(1, 1, 260, ESP_TYPE, "EFI system partition", VFAT),
        part(
            2,
            261,
            16,
            MSR_TYPE,
            "Microsoft reserved partition",
            NOTHING,
        ),
        part(3, 277, c_mib, WINDOWS_TYPE, "Basic data partition", NTFS),
    ];
    if recovery {
        parts.push(part(4, 277 + c_mib, 1024, RECOVERY_TYPE, "Recovery", NTFS));
    }
    disk("/dev/vda", size_mib, parts)
}

pub(crate) fn full_windows_disk(size_mib: u64) -> DiskSpec {
    windows_disk(size_mib, size_mib - 1 - 277, false)
}

impl DiskSpec {
    pub(crate) fn id(&self) -> DiskId {
        DiskId(format!("serial-{}", self.serial))
    }

    pub(crate) fn dev(&self, number: u32) -> String {
        format!("{}{number}", self.path)
    }

    pub(crate) fn with_table(mut self, table: TableChoice) -> Self {
        self.table = table;
        self
    }

    pub(crate) fn with_sequence(mut self, sequence: u64) -> Self {
        self.sequence = sequence;
        self
    }

    pub(crate) fn named(mut self, path: &str) -> Self {
        let leaf = path.trim_start_matches("/dev/");
        path.clone_into(&mut self.path);
        self.serial = format!("SER-{leaf}");
        self
    }
}

pub(crate) fn partuuid(disk_index: usize, number: u32) -> String {
    format!("a0000000-0000-4000-8000-{disk_index:08x}{number:04x}")
}

pub(crate) fn guid(text: &str) -> Guid {
    let parsed = EfiGuid::from_str(text).unwrap();
    Guid::from_disk_bytes(*parsed.as_bytes())
}

fn gpt_table(spec: &DiskSpec, index: usize) -> PartitionTable {
    let entries = spec
        .parts
        .iter()
        .map(|part| GptEntry {
            number: part.number,
            type_guid: guid(part.type_guid),
            unique_guid: guid(&partuuid(index, part.number)),
            first_lba: part.start / SECTOR,
            last_lba: (part.start + part.size) / SECTOR - 1,
            attributes: part.attributes,
            name: part.name.to_owned(),
        })
        .collect();
    let kind = match spec.table {
        TableChoice::Gpt | TableChoice::Hybrid => TableKind::Gpt(Gpt {
            disk_guid: guid(&format!("d0000000-0000-4000-8000-{index:012x}")),
            first_usable_lba: 34,
            last_usable_lba: spec.size / SECTOR - 34,
            entries,
            hybrid_mbr: spec.table == TableChoice::Hybrid,
        }),
        TableChoice::Damaged => TableKind::DamagedGpt(GptDamage::NoHeader),
        TableChoice::Mbr => TableKind::Mbr(Vec::new()),
        TableChoice::Nothing => TableKind::Nothing,
    };
    PartitionTable {
        kind,
        sha256: [1; 32],
    }
}

pub(crate) struct FakeDisks {
    tables: Mutex<HashMap<String, PartitionTable>>,
}

impl FakeDisks {
    pub(crate) fn touch(&self, path: &str) {
        let mut tables = self.tables.lock().unwrap();
        tables.get_mut(path).unwrap().sha256[0] ^= 0xff;
    }

    pub(crate) fn change(&self, path: &str, change: impl FnOnce(&mut Gpt)) {
        let mut tables = self.tables.lock().unwrap();
        let table = tables.get_mut(path).unwrap();
        let TableKind::Gpt(gpt) = &mut table.kind else {
            panic!("only a GPT is changed in these tests");
        };
        change(gpt);
        table.sha256[1] = table.sha256[1].wrapping_add(1);
    }

    pub(crate) fn gpt(&self, path: &str) -> Gpt {
        match &self.tables.lock().unwrap().get(path).unwrap().kind {
            TableKind::Gpt(gpt) => gpt.clone(),
            _ => panic!("{path} holds no GPT"),
        }
    }
}

fn extents_of(gpt: &Gpt) -> Vec<PartitionExtent> {
    gpt.entries
        .iter()
        .map(|entry| PartitionExtent {
            number: entry.number,
            start_bytes: entry.first_lba * SECTOR,
            size_bytes: (entry.last_lba - entry.first_lba + 1) * SECTOR,
        })
        .collect()
}

impl DiskReads for FakeDisks {
    fn fingerprint(
        &self,
        disk: &ScannedDisk,
        _system: &SystemView,
    ) -> Result<Fingerprint, FingerprintError> {
        let tables = self.tables.lock().unwrap();
        let table = tables.get(&disk.view.path);
        let sha = table.map_or([0; 32], |table| table.sha256);
        let partitions = match table.map(|table| &table.kind) {
            Some(TableKind::Gpt(gpt)) => extents_of(gpt),
            _ => disk
                .view
                .partitions
                .iter()
                .map(|partition| PartitionExtent {
                    number: partition.number.unwrap(),
                    start_bytes: partition.start_bytes,
                    size_bytes: partition.size_bytes,
                })
                .collect(),
        };
        Ok(Fingerprint {
            device_number: disk.device_number,
            disk_seq: disk.view.sequence.unwrap(),
            size_bytes: disk.view.size_bytes,
            logical_sector_bytes: disk.view.logical_sector_bytes,
            physical_sector_bytes: disk.view.physical_sector_bytes,
            table: TableSeen::Gpt { partitions },
            table_sha256: units::hex(&sha),
        })
    }

    fn table(&self, path: &str) -> io::Result<PartitionTable> {
        self.tables
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::other("no such disk in this test"))
    }
}

struct NoLogind;

impl Inhibitors for NoLogind {
    fn hold_off_sleep_and_shutdown(&self) -> Inhibiting<'_> {
        Box::pin(async { Err(InhibitRefused("no logind in tests".to_owned())) })
    }
}

pub(crate) struct Rig {
    pub(crate) work: TempDir,
    pub(crate) runner: FakeRunner,
    pub(crate) specs: Vec<DiskSpec>,
    pub(crate) fake_disks: Arc<FakeDisks>,
    pub(crate) efivars: Arc<DirStore>,
    pub(crate) state: BesideState,
    devices: FakeDevices,
}

impl Rig {
    pub(crate) fn new(specs: Vec<DiskSpec>) -> Self {
        let work = TempDir::new().unwrap();
        let root = work.path();
        for dir in [
            "proc/self",
            "sys/block",
            "sys/firmware/efi",
            "root/dev",
            "efivars",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(
            root.join("proc/self/mountinfo"),
            "22 1 0:20 / / rw shared:1 - overlay airootfs rw\n",
        )
        .unwrap();
        fs::write(
            root.join("proc/swaps"),
            "Filename Type Size Used Priority\n",
        )
        .unwrap();
        let mut rig = Self {
            efivars: Arc::new(DirStore::new(root.join("efivars"))),
            work,
            runner: FakeRunner::default(),
            specs: Vec::new(),
            fake_disks: Arc::new(FakeDisks {
                tables: Mutex::new(HashMap::new()),
            }),
            state: BesideState::new(),
            devices: FakeDevices::default(),
        };
        for (index, spec) in specs.into_iter().enumerate() {
            rig.add_disk(index, &spec);
            rig.specs.push(spec);
        }
        let nodes: Vec<Value> = rig
            .specs
            .iter()
            .enumerate()
            .map(|(index, spec)| node_of(index, spec))
            .collect();
        let tree = json!({ "blockdevices": nodes });
        rig.runner.reply(LSBLK, 0, &tree.to_string());
        rig
    }

    fn add_disk(&mut self, index: usize, spec: &DiskSpec) {
        self.devices.attach(&spec.path, number_of(index, 0));
        self.blkid(&spec.path, "PTUUID=0b8c1c3e\nPTTYPE=gpt\n");
        for part in &spec.parts {
            self.devices
                .attach(&spec.dev(part.number), number_of(index, part.number));
            self.blkid(&spec.dev(part.number), &part.blkid);
        }
        self.fake_disks
            .tables
            .lock()
            .unwrap()
            .insert(spec.path.clone(), gpt_table(spec, index));
    }

    pub(crate) fn blkid(&mut self, device: &str, export: &str) {
        let exit_code = if export.is_empty() { 2 } else { 0 };
        self.runner.reply(
            &format!("/usr/bin/blkid -p -o export {device}"),
            exit_code,
            export,
        );
    }

    pub(crate) fn path(&self, relative: &str) -> PathBuf {
        self.work.path().join(relative)
    }

    pub(crate) fn power(&self, on_battery: bool) {
        for (name, files) in [
            (
                "AC",
                [
                    ("type", "Mains\n"),
                    ("online", if on_battery { "0\n" } else { "1\n" }),
                ],
            ),
            ("BAT0", [("type", "Battery\n"), ("capacity", "60\n")]),
        ] {
            let dir = self.path("sys/class/power_supply").join(name);
            fs::create_dir_all(&dir).unwrap();
            for (file, text) in files {
                fs::write(dir.join(file), text).unwrap();
            }
        }
    }

    pub(crate) fn ntfs(&mut self, device: &str, volume_bytes: u64, floor_bytes: u64) {
        self.runner.reply(
            &format!("/usr/bin/ntfsresize --info --no-progress-bar {device}"),
            0,
            &ntfs_info(volume_bytes, floor_bytes),
        );
        self.ntfs_flags(device, 0);
        self.runner.reply(
            &format!("/usr/bin/ntfsls {device}"),
            0,
            "Windows\nProgram Files\n",
        );
    }

    pub(crate) fn ntfs_flags(&mut self, device: &str, flags: u32) {
        self.runner.reply(
            &format!("/usr/bin/ntfsinfo -m {device}"),
            0,
            &format!("Volume Name: Windows\nVolume Flags:       0x{flags:04x} ()\n"),
        );
    }

    pub(crate) fn hiberfil(&mut self, device: &str, head: &str) {
        self.runner.reply(
            &format!("/usr/bin/ntfsls {device}"),
            0,
            "Windows\nhiberfil.sys\n",
        );
        self.runner.reply(
            &format!("/usr/bin/bash -c {PEEK_SCRIPT} bash {device} /usr/bin/ntfscat /usr/bin/head"),
            0,
            head,
        );
    }

    pub(crate) fn esp_windows(&mut self, device: &str, partuuid: &str, free_bytes: u64) {
        self.esp_files(
            device,
            "::/EFI\n::/EFI/Microsoft\n::/EFI/Microsoft/Boot\n::/EFI/Microsoft/Boot/bootmgfw.efi\n::/EFI/BOOT\n::/EFI/BOOT/BOOTX64.EFI\n",
            free_bytes,
        );
        self.boot_entry(0, partuuid, BOOT_MANAGER, BOOT_MANAGER_LOADER);
    }

    pub(crate) fn esp_files(&mut self, device: &str, listing: &str, free_bytes: u64) {
        self.runner
            .reply(&format!("/usr/bin/mdir -/ -b -i {device} ::"), 0, listing);
        self.runner.reply(
            &format!("/usr/bin/mdir -i {device} ::"),
            0,
            &format!(" Volume in drive : is SYSTEM\n\n        4 files          1 000 bytes\n   {free_bytes} bytes free\n"),
        );
        self.runner
            .reply(&format!("/usr/bin/fsck.fat -n {device}"), 0, "");
    }

    pub(crate) fn boot_entry(&self, number: u16, partuuid: &str, description: &str, loader: &str) {
        let name = BootNumber(number).variable_name();
        let option = load_option(partuuid, description, loader);
        self.efivars.put(&name, &Variable::stored(option)).unwrap();
    }

    pub(crate) fn boot_order(&self, order: &[u16]) {
        let numbers: Vec<BootNumber> = order.iter().copied().map(BootNumber).collect();
        self.efivars
            .put(
                &VariableName::global("BootOrder"),
                &Variable::stored(encode_boot_numbers(&numbers)),
            )
            .unwrap();
    }

    pub(crate) fn partition_node(&self, disk_index: usize, number: u32) {
        let spec = &self.specs[disk_index];
        partition_node(
            self.work.path(),
            spec.path.trim_start_matches("/dev/"),
            number,
            &partuuid(disk_index, number),
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each argument is a separate input of one call and no subset of them is passed around together"
    )]
    pub(crate) fn ext(
        &mut self,
        device: &str,
        state: &str,
        features: &str,
        block_count: u64,
        free_blocks: u64,
    ) {
        self.runner.reply(
            &format!("/usr/bin/dumpe2fs -h {device}"),
            0,
            &ext_super_text(state, features, block_count, free_blocks),
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each argument is a separate input of one call and no subset of them is passed around together"
    )]
    pub(crate) fn btrfs(
        &mut self,
        device: &str,
        fsid: &str,
        devices: u64,
        log_root: u64,
        used: u64,
        total: u64,
    ) {
        self.runner.reply(
            &format!("/usr/bin/btrfs inspect-internal dump-super {device}"),
            0,
            &btrfs_super_text(fsid, devices, log_root, used, total),
        );
    }

    pub(crate) fn neighbour_root(&mut self, device: &str, fs_type: &str, files: &[(&str, &str)]) {
        let leaf = device.trim_start_matches("/dev/").replace('/', "-");
        let target = self.path("neighbour-mount").join(leaf);
        for (name, text) in files {
            let file = target.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let options = if fs_type == "btrfs" {
            "ro,nosuid,nodev,noexec,rescue=nologreplay"
        } else {
            "ro,nosuid,nodev,noexec,noload"
        };
        let at = target.display().to_string();
        self.runner.reply(
            &format!("/usr/bin/mount -o {options} -t {fs_type} {device} {at}"),
            0,
            "",
        );
        self.runner.reply(&format!("/usr/bin/umount {at}"), 0, "");
    }

    pub(crate) fn windows_ready(&mut self) {
        let spec = self.specs[0].clone();
        for part in spec.parts.iter().filter(|part| part.blkid == NTFS) {
            let floor = if part.number == 3 {
                40 * GIB
            } else {
                part.size / 2
            };
            self.ntfs(&spec.dev(part.number), part.size, floor);
        }
        self.esp_windows(&spec.dev(1), &partuuid(0, 1), 200 * MIB);
    }

    pub(crate) fn context(&mut self) -> Ctx {
        let root = self.work.path();
        StepContext {
            runner: std::mem::take(&mut self.runner),
            devices: std::mem::take(&mut self.devices),
            system: SystemView {
                sys: root.join("sys"),
                proc: root.join("proc"),
                root: root.join("root"),
                power_supplies: root.join("sys/class/power_supply"),
                held_read_only: BTreeSet::new(),
            },
            disks: Arc::clone(&self.fake_disks) as Arc<dyn DiskReads>,
            efivars: Arc::clone(&self.efivars) as Arc<dyn mars_efi::VariableStore>,
            logind: Arc::new(NoLogind),
            work_dir: root.to_owned(),
        }
    }

    pub(crate) fn request(&self, disk_index: usize, kind: PlanKind) -> PlanRequest {
        let spec = &self.specs[disk_index];
        PlanRequest {
            disk: spec.id(),
            sequence: spec.sequence,
            kind,
            encrypt: false,
        }
    }
}

pub(crate) fn ntfs_info(volume_bytes: u64, floor_bytes: u64) -> String {
    format!(
        "Cluster size       : 4096 bytes\nCurrent volume size: {volume_bytes} bytes ({} MB)\nYou might resize at {floor_bytes} bytes or {} MB (freeing {} MB).\n",
        volume_bytes / 1_000_000,
        floor_bytes / 1_000_000,
        (volume_bytes - floor_bytes) / 1_000_000
    )
}

pub(crate) fn load_option(partuuid: &str, description: &str, loader: &str) -> Vec<u8> {
    let signature = *EfiGuid::from_str(partuuid).unwrap().as_bytes();
    let mut hard_drive = Vec::new();
    hard_drive.extend_from_slice(&1u32.to_le_bytes());
    hard_drive.extend_from_slice(&2048u64.to_le_bytes());
    hard_drive.extend_from_slice(&532_480u64.to_le_bytes());
    hard_drive.extend_from_slice(&signature);
    hard_drive.extend_from_slice(&[2, 2]);
    let mut file: Vec<u8> = loader.encode_utf16().flat_map(u16::to_le_bytes).collect();
    file.extend_from_slice(&[0, 0]);
    let mut path = Vec::new();
    for (kind, subtype, data) in [
        (4u8, 1u8, hard_drive),
        (4, 4, file),
        (0x7f, 0xff, Vec::new()),
    ] {
        path.push(kind);
        path.push(subtype);
        path.extend_from_slice(&u16::try_from(4 + data.len()).unwrap().to_le_bytes());
        path.extend_from_slice(&data);
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&u16::try_from(path.len()).unwrap().to_le_bytes());
    for unit in description.encode_utf16().chain([0]) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&path);
    bytes
}

pub(crate) fn partition_node(work: &Path, disk_name: &str, number: u32, partuuid: &str) {
    let name = format!("{disk_name}{number}");
    fs::write(work.join("root/dev").join(&name), "").unwrap();
    let by_partuuid = work.join("root/dev/disk/by-partuuid");
    fs::create_dir_all(&by_partuuid).unwrap();
    symlink(format!("../../{name}"), by_partuuid.join(partuuid)).unwrap();
    let in_devices = work
        .join("sys/devices/virtual/test")
        .join(disk_name)
        .join(&name);
    fs::create_dir_all(&in_devices).unwrap();
    fs::write(in_devices.join("partition"), format!("{number}\n")).unwrap();
    fs::write(in_devices.join("dev"), format!("254:{number}\n")).unwrap();
    let class = work.join("sys/class/block");
    fs::create_dir_all(&class).unwrap();
    symlink(&in_devices, class.join(&name)).unwrap();
}

const PEEK_SCRIPT: &str = r#""$2" -- "$1" /hiberfil.sys 2>/dev/null | "$3" -c 4096"#;

pub(crate) fn hiberfil_head(magic: &str) -> String {
    format!("{magic}{}", "\0".repeat(4096 - magic.len()))
}

pub(crate) fn ext_super_text(
    state: &str,
    features: &str,
    block_count: u64,
    free_blocks: u64,
) -> String {
    format!(
        "Filesystem volume name:   <none>\nFilesystem features:      has_journal ext_attr extent {features}\nFilesystem state:         {state}\nBlock count:              {block_count}\nReserved block count:     1000\nFree blocks:              {free_blocks}\nBlock size:               4096\n"
    )
}

pub(crate) fn btrfs_super_text(
    fsid: &str,
    devices: u64,
    log_root: u64,
    used: u64,
    total: u64,
) -> String {
    format!(
        "fsid\t\t\t{fsid}\nbytes_used\t\t{used}\nnum_devices\t\t{devices}\nlog_root\t\t{log_root}\nincompat_flags\t\t0x361\ncompat_ro_flags\t\t0x0\ndev_item.total_bytes\t{total}\ndev_item.devid\t\t{BTRFS_DEVID}\n"
    )
}

fn number_of(disk_index: usize, number: u32) -> DeviceNumber {
    DeviceNumber {
        major: 254,
        minor: u32::try_from(disk_index).unwrap() * 16 + number,
    }
}

fn node_of(index: usize, spec: &DiskSpec) -> Value {
    let children: Vec<Value> = spec
        .parts
        .iter()
        .map(|part| {
            let name = format!("{}{}", spec.path.trim_start_matches("/dev/"), part.number);
            json!({
                "name": name, "kname": name, "path": format!("/dev/{name}"), "type": "part",
                "size": part.size, "start": part.start / SECTOR, "ro": false, "rm": false,
                "tran": null, "model": null, "serial": null, "wwn": null,
                "log-sec": 512, "phy-sec": 512, "partn": part.number,
                "uuid": part.fs_uuid, "label": null, "mountpoints": [null],
                "maj:min": number_of(index, part.number).to_string(),
            })
        })
        .collect();
    let name = spec.path.trim_start_matches("/dev/");
    json!({
        "name": name, "kname": name, "path": spec.path, "type": "disk",
        "size": spec.size, "start": null, "ro": false, "rm": false,
        "tran": null, "model": "Test Disk", "serial": spec.serial, "wwn": null,
        "log-sec": 512, "phy-sec": 512, "partn": null, "uuid": null, "label": null,
        "mountpoints": [null], "maj:min": number_of(index, 0).to_string(),
        "disk-seq": spec.sequence, "children": children,
    })
}

pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

pub(crate) fn scan_of(ctx: &Ctx, state: &BesideState) -> Scan {
    block_on(scan_machine(ctx, state)).unwrap()
}

pub(crate) fn disk_of(scan: &Scan, path: &str) -> Disk {
    scan.disks
        .iter()
        .find(|scanned| scanned.view.path == path)
        .unwrap()
        .view
        .clone()
}

pub(crate) fn plan_of(
    ctx: &Ctx,
    state: &BesideState,
    request: &PlanRequest,
) -> Result<Plan, PlanRefusal> {
    block_on(plan_now(ctx, state, request))
}

pub(crate) fn free_option(disk: &Disk) -> BesideOption {
    disk.beside
        .iter()
        .find(|option| matches!(option.kind, BesideKind::FreeSpace { .. }))
        .cloned()
        .expect("the disk offers its free space")
}

pub(crate) fn shrink_option(disk: &Disk, number: u32) -> BesideOption {
    disk
        .beside
        .iter()
        .find(|option| matches!(option.kind, BesideKind::Shrink { partition, .. } if partition == number))
        .cloned()
        .expect("the disk offers to shrink that partition")
}

pub(crate) fn why(option: &BesideOption) -> Option<Refusal> {
    match &option.availability {
        Availability::Available => None,
        Availability::Refused { why } => Some(why.clone()),
    }
}

pub(crate) fn every_option_refused_with(disk: &Disk, expected: &Refusal) -> bool {
    !disk.beside.is_empty()
        && disk
            .beside
            .iter()
            .all(|option| why(option).as_ref() == Some(expected))
}

pub(crate) fn free_region(disk: &Disk) -> mars_install_proto::Region {
    match free_option(disk).kind {
        BesideKind::FreeSpace { region } => region,
        BesideKind::Shrink { .. } => unreachable!("free_option returns free space"),
    }
}

impl Rig {
    pub(crate) fn mounted(&self, disk_index: usize, number: u32, at: &str) {
        let spec = &self.specs[disk_index];
        let line = format!(
            "40 22 {} / {at} rw - ext4 {} rw\n",
            number_of(disk_index, number),
            spec.dev(number)
        );
        let path = self.path("proc/self/mountinfo");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str(&line);
        fs::write(path, text).unwrap();
    }

    pub(crate) fn busy(&mut self, device: &str) {
        self.devices
            .answer(device, mars_installd::devices::ExclusiveOpen::Busy);
    }
}
