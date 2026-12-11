#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::fs::File;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;

use mars_efi::BootNumber;
use mars_efi::DirStore;
use mars_efi::FirmwareSnapshot;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_efi::encode_boot_numbers;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::Plan;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_installd::devices::FakeDevices;
use mars_installd::journal::Phase;
use mars_installd::plan::ChosenDisk;
use mars_installd::plan::Fingerprint;
use mars_installd::plan::FingerprintError;
use mars_installd::plan::PartitionExtent;
use mars_installd::plan::TableSeen;
use mars_installd::plan::plan_whole_disk;
use mars_installd::runner::ChildFd;
use mars_installd::runner::Effect;
use mars_installd::runner::FakeRunner;
use mars_installd::runner::LockedBytes;
use mars_installd::runner::RecordedCall;
use mars_installd::runner::SecretKind;
use mars_installd::scan::DeviceNumber;
use mars_installd::scan::ScannedDisk;
use mars_installd::scan::SystemView;
use mars_installd::scan::scan;
use mars_installd::steps::Argon2Cost;
use mars_installd::steps::DiskReads;
use mars_installd::steps::FirmwareEntry;
use mars_installd::steps::FormatInputs;
use mars_installd::steps::Inhibiting;
use mars_installd::steps::Inhibitor;
use mars_installd::steps::Inhibitors;
use mars_installd::steps::Opened;
use mars_installd::steps::Partitioned;
use mars_installd::steps::RecoveryKey;
use mars_installd::steps::StepContext;
use mars_installd::steps::StepError;
use mars_installd::steps::add_firmware_entry;
use mars_installd::steps::enrol_keys;
use mars_installd::steps::format_and_open;
use mars_installd::steps::keys::check_final_header;
use mars_installd::steps::luks_dump::LuksHeader;
use mars_installd::steps::partition_whole_disk;
use mars_installd::steps::preflight;
use mars_installd::table::Gpt;
use mars_installd::table::GptEntry;
use mars_installd::table::Guid as TableGuid;
use mars_installd::table::PartitionTable;
use mars_installd::table::TableKind;
use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;

const LSBLK: &str = "/usr/bin/lsblk --json --bytes --tree -o NAME,KNAME,PATH,TYPE,SIZE,START,RO,RM,TRAN,MODEL,SERIAL,WWN,LOG-SEC,PHY-SEC,PARTN,UUID,LABEL,MOUNTPOINTS,MAJ:MIN,DISK-SEQ";
const FIXTURE: &str = include_str!("fixtures/laptop-and-stick.json");
const MOUNTS: &str = "\
22 1 0:20 / / rw shared:1 - overlay airootfs rw
31 22 7:0 / /run/archiso/airootfs ro shared:3 - squashfs /dev/loop0 ro
30 22 8:1 / /run/archiso/bootmnt ro shared:2 - iso9660 /dev/sda1 ro
40 22 254:0 / /run/media/mars/data rw shared:4 - ext4 /dev/mapper/data rw
";
const DISK: &str = "/dev/nvme0n1";
const PASSPHRASE: &[u8] = b"correct horse battery staple";
const RECOVERY_KEY: &str =
    "cbdefghi-jklnrtuv-cbdefghi-jklnrtuv-cbdefghi-jklnrtuv-cbdefghi-jklnrtuv";
const LOADER: &str = r"\EFI\systemd\systemd-bootx64.efi";
const COST: Argon2Cost = Argon2Cost {
    iterations: 4,
    memory_kib: 1_048_576,
    parallel: 4,
};

struct Names {
    esp_partuuid: String,
    esp: String,
    root: String,
    luks: String,
}

struct FakeDisks {
    fingerprint: Fingerprint,
    table: PartitionTable,
}

impl DiskReads for FakeDisks {
    fn fingerprint(
        &self,
        _disk: &ScannedDisk,
        _system: &SystemView,
    ) -> Result<Fingerprint, FingerprintError> {
        Ok(self.fingerprint.clone())
    }

    fn table(&self, _path: &str) -> io::Result<PartitionTable> {
        Ok(self.table.clone())
    }
}

struct AlwaysInhibits;

impl Inhibitors for AlwaysInhibits {
    fn hold_off_sleep_and_shutdown(&self) -> Inhibiting<'_> {
        Box::pin(async { Ok(Inhibitor::holding(File::open("/dev/null").unwrap().into())) })
    }
}

struct Install {
    dir: TempDir,
    ctx: StepContext<FakeRunner, FakeDevices>,
    plan: Plan,
    chosen: ChosenDisk,
    names: Names,
    efivars: Arc<DirStore>,
}

struct Setup {
    root: TempDir,
    system: SystemView,
    runner: FakeRunner,
    devices: FakeDevices,
}

impl Setup {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        let system = SystemView {
            sys: root.path().join("sys"),
            proc: root.path().join("proc"),
            root: root.path().join("root"),
            power_supplies: root.path().join("sys/class/power_supply"),
            held_read_only: BTreeSet::new(),
        };
        for dir in [
            "proc/self",
            "sys/firmware/efi",
            "sys/block/loop0/loop",
            "root/dev",
            "efivars",
            "work",
        ] {
            fs::create_dir_all(root.path().join(dir)).unwrap();
        }
        write(
            &system.sys.join("block/loop0/loop/backing_file"),
            "/run/archiso/bootmnt/arch/airootfs.sfs\n",
        );
        write(&system.proc.join("self/mountinfo"), MOUNTS);
        write(
            &system.proc.join("swaps"),
            "Filename Type Size Used Priority\n/dev/zram0 partition 4 0 100\n",
        );
        write(
            &system.proc.join("cmdline"),
            "archisobasedir=arch archisosearchuuid=2026-12-07-10-00-00-00\n",
        );
        write(&system.sys.join("block/nvme0n1/queue/rotational"), "0\n");
        let mut setup = Self {
            root,
            system,
            runner: FakeRunner::default(),
            devices: FakeDevices::default(),
        };
        let tree: Value = serde_json::from_str(FIXTURE).unwrap();
        setup.runner.reply(LSBLK, 0, &tree.to_string());
        attach_all(&mut setup.devices, &tree["blockdevices"]);
        for device in [DISK, "/dev/sdb", "/dev/vda"] {
            setup.blkid(device, "PTUUID=0b8c1c3e\nPTTYPE=gpt\n");
        }
        setup.blkid(
            "/dev/nvme0n1p1",
            "TYPE=vfat\nUSAGE=filesystem\nLABEL=SYSTEM\n",
        );
        setup.blkid(
            "/dev/nvme0n1p3",
            "TYPE=ntfs\nUSAGE=filesystem\nLABEL=Windows\n",
        );
        setup.blkid("/dev/sdb1", "TYPE=crypto_LUKS\nUSAGE=crypto\n");
        setup
    }

    fn blkid(&mut self, device: &str, export: &str) {
        self.runner
            .reply(&format!("/usr/bin/blkid -p -o export {device}"), 0, export);
    }

    fn scanned_target(&self) -> ScannedDisk {
        let scan = runtime()
            .block_on(scan(&self.runner, &self.devices, &self.system))
            .unwrap();
        scan.disks
            .into_iter()
            .find(|disk| disk.view.path == DISK)
            .unwrap()
    }
}

impl Install {
    fn new(
        adjust: impl FnOnce(&mut FakeRunner, &Names, &mut Fingerprint, &mut PartitionTable),
    ) -> Self {
        let mut setup = Setup::new();
        let scanned = setup.scanned_target();
        let mut fingerprint = fingerprint_of(&scanned);
        let plan = plan_whole_disk(&scanned, &fingerprint, true).unwrap();
        let names = Names {
            esp_partuuid: plan.body.partitions[0].partuuid.clone(),
            esp: format!("/dev/disk/by-partuuid/{}", plan.body.partitions[0].partuuid),
            root: format!("/dev/disk/by-partuuid/{}", plan.body.partitions[1].partuuid),
            luks: plan.body.luks_uuid.clone().unwrap(),
        };
        let efivars = Arc::new(DirStore::new(setup.root.path().join("efivars")));
        seed_windows(&efivars);
        make_partition_nodes(&setup.system, &plan);
        let mut table = table_of(&plan);
        script_happy_install(&mut setup.runner, &setup.system, &plan, &names, &efivars);
        adjust(&mut setup.runner, &names, &mut fingerprint, &mut table);
        let chosen = ChosenDisk {
            id: scanned.view.id.clone(),
            sequence: scanned.view.sequence.unwrap(),
        };
        let store: Arc<dyn VariableStore> = Arc::clone(&efivars) as Arc<dyn VariableStore>;
        let ctx = StepContext {
            runner: setup.runner,
            devices: setup.devices,
            system: setup.system,
            disks: Arc::new(FakeDisks { fingerprint, table }),
            efivars: store,
            logind: Arc::new(AlwaysInhibits),
            work_dir: setup.root.path().join("work"),
        };
        Self {
            dir: setup.root,
            ctx,
            plan,
            chosen,
            names,
            efivars,
        }
    }

    fn calls_after_scans(&self) -> Vec<String> {
        self.ctx
            .runner
            .calls()
            .iter()
            .filter(|call| !call.command_line.starts_with("/usr/bin/lsblk"))
            .filter(|call| !call.command_line.starts_with("/usr/bin/blkid"))
            .map(script_line)
            .collect()
    }

    fn writes(&self) -> Vec<String> {
        self.ctx
            .runner
            .calls()
            .iter()
            .filter(|call| call.effect == Effect::Writes)
            .map(script_line)
            .collect()
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn attach_all(devices: &mut FakeDevices, nodes: &Value) {
    for node in nodes.as_array().unwrap() {
        let number: DeviceNumber = node["maj:min"].as_str().unwrap().parse().unwrap();
        devices.attach(node["path"].as_str().unwrap(), number);
        if let Some(children) = node.get("children") {
            attach_all(devices, children);
        }
    }
}

fn script_line(call: &RecordedCall) -> String {
    let mut line = call.command_line.clone();
    for (fd, kind) in &call.secrets {
        write!(line, " {}<{kind}", fd.number()).expect("writing to a String never fails");
    }
    line
}

fn fingerprint_of(scanned: &ScannedDisk) -> Fingerprint {
    Fingerprint {
        device_number: scanned.device_number,
        disk_seq: scanned.view.sequence.unwrap(),
        size_bytes: scanned.view.size_bytes,
        logical_sector_bytes: scanned.view.logical_sector_bytes,
        physical_sector_bytes: scanned.view.physical_sector_bytes,
        table: TableSeen::Gpt {
            partitions: scanned
                .view
                .partitions
                .iter()
                .map(|partition| PartitionExtent {
                    number: partition.number.unwrap(),
                    start_bytes: partition.start_bytes,
                    size_bytes: partition.size_bytes,
                })
                .collect(),
        },
        table_sha256: "ab".repeat(32),
    }
}

fn table_guid(text: &str) -> TableGuid {
    let parsed: mars_efi::Guid = text.parse().unwrap();
    TableGuid::from_disk_bytes(*parsed.as_bytes())
}

fn table_of(plan: &Plan) -> PartitionTable {
    let entries = plan
        .body
        .partitions
        .iter()
        .map(|planned| GptEntry {
            number: planned.number,
            type_guid: table_guid(&planned.type_guid),
            unique_guid: table_guid(&planned.partuuid),
            first_lba: planned.start_bytes / 512,
            last_lba: (planned.start_bytes + planned.size_bytes) / 512 - 1,
            attributes: if planned.no_auto { 1 << 63 } else { 0 },
            name: planned.name.clone(),
        })
        .collect();
    PartitionTable {
        kind: TableKind::Gpt(Gpt {
            disk_guid: table_guid("3f2e1d0c-4b5a-4968-8776-655443322110"),
            first_usable_lba: 34,
            last_usable_lba: plan.body.size_bytes / 512 - 34,
            entries,
            hybrid_mbr: false,
        }),
        sha256: [0; 32],
    }
}

fn sfdisk_listing(plan: &Plan) -> String {
    let partitions: Vec<Value> = plan
        .body
        .partitions
        .iter()
        .map(|planned| {
            let mut listed = json!({
                "node": format!("{DISK}p{}", planned.number),
                "start": planned.start_bytes / 512,
                "size": planned.size_bytes / 512,
                "type": planned.type_guid.to_ascii_uppercase(),
                "uuid": planned.partuuid.to_ascii_uppercase(),
                "name": planned.name,
            });
            if planned.no_auto {
                listed["attrs"] = json!("GUID:63");
            }
            listed
        })
        .collect();
    json!({"partitiontable": {"label": "gpt", "device": DISK, "unit": "sectors",
        "sectorsize": 512, "partitions": partitions}})
    .to_string()
}

fn luks_dump(slots: &[(&str, &str)], recovery_token: bool) -> String {
    let keyslots: serde_json::Map<String, Value> = slots
        .iter()
        .map(|(number, kdf)| {
            (
                (*number).to_owned(),
                json!({"type": "luks2", "kdf": {"type": kdf}}),
            )
        })
        .collect();
    let tokens = if recovery_token {
        json!({"0": {"type": "systemd-recovery", "keyslots": ["1"]}})
    } else {
        json!({})
    };
    json!({
        "keyslots": keyslots,
        "tokens": tokens,
        "segments": {"0": {"type": "crypt", "offset": "16777216", "size": "dynamic",
            "encryption": "aes-xts-plain64", "sector_size": 4096}},
        "digests": {},
        "config": {"json_size": "12288", "keyslots_size": "16744448"}
    })
    .to_string()
}

fn utf16_with_nul(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn load_option(label: &str, esp_partuuid: &str, loader: &str) -> Vec<u8> {
    let partition: mars_efi::Guid = esp_partuuid.parse().unwrap();
    let mut path = vec![4, 1, 42, 0];
    path.extend(1_u32.to_le_bytes());
    path.extend(2048_u64.to_le_bytes());
    path.extend(4_194_304_u64.to_le_bytes());
    path.extend(partition.as_bytes());
    path.extend([2, 2]);
    let file = utf16_with_nul(loader);
    path.extend([4, 4]);
    path.extend(u16::try_from(file.len() + 4).unwrap().to_le_bytes());
    path.extend(file);
    path.extend([0x7f, 0xff, 4, 0]);
    let mut option = 1_u32.to_le_bytes().to_vec();
    option.extend(u16::try_from(path.len()).unwrap().to_le_bytes());
    option.extend(utf16_with_nul(label));
    option.extend(path);
    option
}

fn seed_windows(efivars: &DirStore) {
    let windows = load_option(
        "Windows Boot Manager",
        "5b3e8f21-77a0-4c55-9e1b-2a6f0d9c3e44",
        r"\EFI\Microsoft\Boot\bootmgfw.efi",
    );
    efivars
        .put(&BootNumber(0).variable_name(), &Variable::stored(windows))
        .unwrap();
    put_order(efivars, &[BootNumber(0)]);
}

fn put_order(efivars: &DirStore, order: &[BootNumber]) {
    efivars
        .put(
            &VariableName::global("BootOrder"),
            &Variable::stored(encode_boot_numbers(order)),
        )
        .unwrap();
}

fn make_partition_nodes(system: &SystemView, plan: &Plan) {
    for planned in &plan.body.partitions {
        let name = format!("nvme0n1p{}", planned.number);
        write(&system.root.join("dev").join(&name), "");
        let by_partuuid = system.root.join("dev/disk/by-partuuid");
        fs::create_dir_all(&by_partuuid).unwrap();
        symlink(format!("../../{name}"), by_partuuid.join(&planned.partuuid)).unwrap();
        let in_devices = system
            .sys
            .join("devices/pci0000:00/nvme/nvme0n1")
            .join(&name);
        write(
            &in_devices.join("partition"),
            &format!("{}\n", planned.number),
        );
        fs::create_dir_all(system.sys.join("class/block")).unwrap();
        symlink(&in_devices, system.sys.join("class/block").join(&name)).unwrap();
    }
}

fn open_mapper(system: &SystemView, luks: &str) {
    write(&system.root.join("dev/dm-0"), "");
    fs::create_dir_all(system.root.join("dev/mapper")).unwrap();
    symlink("../dm-0", system.root.join("dev/mapper/root")).unwrap();
    write(
        &system.sys.join("block/dm-0/dm/uuid"),
        &format!("CRYPT-LUKS2-{}-root\n", luks.replace('-', "")),
    );
    fs::create_dir_all(system.sys.join("block/dm-0/slaves/nvme0n1p2")).unwrap();
}

fn script_happy_install(
    runner: &mut FakeRunner,
    system: &SystemView,
    plan: &Plan,
    names: &Names,
    efivars: &Arc<DirStore>,
) {
    for device in [DISK, "/dev/nvme0n1p1", "/dev/nvme0n1p3"] {
        runner.reply(&format!("/usr/bin/blockdev --setrw {device}"), 0, "");
        runner.reply(&format!("/usr/bin/wipefs --all --lock=yes {device}"), 0, "");
    }
    runner.reply(
        &format!("/usr/bin/sfdisk --lock=yes --wipe always --wipe-partitions always {DISK}"),
        0,
        "",
    );
    runner.reply(&format!("/usr/bin/partx --update {DISK}"), 0, "");
    runner.reply("/usr/bin/udevadm settle --timeout=30", 0, "");
    runner.reply(
        &format!("/usr/bin/sfdisk --json {DISK}"),
        0,
        &sfdisk_listing(plan),
    );
    script_format(runner, system, plan, names);
    script_keys(runner, names);
    script_firmware(runner, names, efivars);
}

fn script_format(runner: &mut FakeRunner, system: &SystemView, plan: &Plan, names: &Names) {
    let work = system.root.parent().unwrap().join("work");
    runner.reply(
        &format!(
            "/usr/bin/mkfs.vfat -F 32 -n MARS-EFI -i {} {}",
            plan.body.esp_volume_id, names.esp
        ),
        0,
        "",
    );
    runner.reply(
        &format!(
            "/usr/bin/mount --types vfat --options umask=0077,nosuid,nodev,noexec {} {}",
            names.esp,
            work.join("esp").display()
        ),
        0,
        "",
    );
    runner.reply(&luks_format(names), 0, "");
    let open = luks_open(names);
    runner.reply(&open, 0, "");
    let mapper_system = system.clone();
    let luks = names.luks.clone();
    runner.when_run(&open, Box::new(move || open_mapper(&mapper_system, &luks)));
    let dump = format!(
        "/usr/bin/cryptsetup luksDump --dump-json-metadata {}",
        names.root
    );
    let fresh = luks_dump(&[("31", "pbkdf2")], false);
    runner.reply(&dump, 0, &fresh);
    runner.reply_then(&dump, 0, &fresh);
    runner.reply_then(
        &dump,
        0,
        &luks_dump(&[("0", "argon2id"), ("1", "pbkdf2")], true),
    );
    runner.reply(
        &format!("/usr/bin/cryptsetup luksUUID {}", names.root),
        0,
        &format!("{}\n", names.luks),
    );
}

fn luks_format(names: &Names) -> String {
    format!(
        "/usr/bin/cryptsetup luksFormat --batch-mode --type luks2 --uuid {} --key-slot 31 \
         --pbkdf pbkdf2 --pbkdf-force-iterations 1000 --cipher aes-xts-plain64 --key-size 512 \
         --sector-size 4096 --key-file /dev/fd/3 {} 3<temporary_key",
        names.luks, names.root
    )
}

fn luks_open(names: &Names) -> String {
    format!(
        "/usr/bin/cryptsetup open --type luks2 --key-file /dev/fd/3 --allow-discards \
         --perf-no_read_workqueue --persistent {} root 3<temporary_key",
        names.root
    )
}

fn add_key(names: &Names) -> String {
    format!(
        "/usr/bin/cryptsetup luksAddKey --key-slot 0 --pbkdf argon2id --pbkdf-force-iterations 4 \
         --pbkdf-memory 1048576 --pbkdf-parallel 4 --key-file /dev/fd/3 {} /dev/fd/4 \
         3<temporary_key 4<passphrase",
        names.root
    )
}

fn test_key(names: &Names, kind: &str) -> String {
    format!(
        "/usr/bin/cryptsetup open --test-passphrase --key-file /dev/fd/3 {} 3<{kind}",
        names.root
    )
}

fn script_keys(runner: &mut FakeRunner, names: &Names) {
    runner.reply(&add_key(names), 0, "");
    runner.reply(
        &format!(
            "/usr/bin/systemd-cryptenroll --recovery-key --unlock-key-file=/dev/fd/3 {} \
             3<temporary_key",
            names.root
        ),
        0,
        &format!("{RECOVERY_KEY}\n"),
    );
    runner.reply(
        &format!(
            "/usr/bin/cryptsetup luksKillSlot --key-file /dev/fd/3 {} 31 3<passphrase",
            names.root
        ),
        0,
        "",
    );
    runner.reply(&test_key(names, "passphrase"), 0, "");
    runner.reply(&test_key(names, "recovery_key"), 0, "");
    runner.complain(
        &test_key(names, "temporary_key"),
        2,
        "No key available with this passphrase.\n",
    );
}

fn create_entry() -> String {
    format!(
        "/usr/bin/efibootmgr --create-only --disk {DISK} --part 1 --loader {LOADER} --label Mars"
    )
}

fn script_firmware(runner: &mut FakeRunner, names: &Names, efivars: &Arc<DirStore>) {
    let create = create_entry();
    runner.reply(&create, 0, "");
    let store = Arc::clone(efivars);
    let ours = load_option("Mars", &names.esp_partuuid, LOADER);
    runner.when_run(
        &create,
        Box::new(move || {
            store
                .put(
                    &BootNumber(1).variable_name(),
                    &Variable::stored(ours.clone()),
                )
                .unwrap();
        }),
    );
    let order = "/usr/bin/efibootmgr --bootorder 0001,0000";
    runner.reply(order, 0, "");
    let store = Arc::clone(efivars);
    runner.when_run(
        order,
        Box::new(move || put_order(&store, &[BootNumber(1), BootNumber(0)])),
    );
    let next = "/usr/bin/efibootmgr --bootnext 0001";
    runner.reply(next, 0, "");
    let store = Arc::clone(efivars);
    runner.when_run(
        next,
        Box::new(move || {
            store
                .put(
                    &VariableName::global("BootNext"),
                    &Variable::stored(encode_boot_numbers(&[BootNumber(1)])),
                )
                .unwrap();
        }),
    );
}

fn unfinished() -> DiskEffect {
    DiskEffect::unfinished(vec![
        UnfinishedAction::InstallAgain,
        UnfinishedAction::Leave,
    ])
}

async fn format_through(install: &Install) -> (Partitioned, Opened) {
    let ctx = &install.ctx;
    let mut prepared = preflight(ctx, &install.plan, &install.chosen)
        .await
        .unwrap();
    let partitioned = partition_whole_disk(
        ctx,
        &install.plan,
        &install.chosen,
        &prepared.target,
        &mut prepared.ledger,
    )
    .await
    .unwrap();
    let inputs = FormatInputs {
        plan: &install.plan,
        partitioned: &partitioned,
        install_id: &prepared.install_id,
        firmware: &prepared.firmware,
        iso_build: "2026.12.10",
    };
    let opened = format_and_open(ctx, &inputs).await.unwrap();
    (partitioned, opened)
}

fn install_everything(install: &Install) -> RecoveryKey {
    let ctx = &install.ctx;
    let passphrase = LockedBytes::copy_of(PASSPHRASE).unwrap();
    runtime().block_on(async {
        let (partitioned, mut opened) = format_through(install).await;
        assert_eq!(opened.root_device, "/dev/mapper/root");
        let recovery = enrol_keys(
            ctx,
            &partitioned.root.node,
            &mut opened.temporary_key,
            &passphrase,
            Some(COST),
        )
        .await
        .unwrap();
        assert!(opened.temporary_key.is_none());
        opened.journal.set_phase(Phase::Checked).await.unwrap();
        let entry = add_firmware_entry(ctx, &mut opened.journal, &install.names.esp_partuuid)
            .await
            .unwrap();
        assert!(matches!(entry, FirmwareEntry::Added(BootNumber(1))));
        assert_eq!(opened.journal.record().phase, Phase::EntryWritten);
        assert!(opened.journal.record().firmware.is_some());
        recovery
    })
}

fn golden_disk_commands(install: &Install) -> Vec<String> {
    let names = &install.names;
    let work = install.dir.path().join("work");
    vec![
        format!("/usr/bin/blockdev --setrw {DISK}"),
        "/usr/bin/blockdev --setrw /dev/nvme0n1p1".to_owned(),
        "/usr/bin/blockdev --setrw /dev/nvme0n1p3".to_owned(),
        "/usr/bin/wipefs --all --lock=yes /dev/nvme0n1p1".to_owned(),
        "/usr/bin/wipefs --all --lock=yes /dev/nvme0n1p3".to_owned(),
        format!("/usr/bin/wipefs --all --lock=yes {DISK}"),
        format!("/usr/bin/sfdisk --lock=yes --wipe always --wipe-partitions always {DISK}"),
        format!("/usr/bin/partx --update {DISK}"),
        "/usr/bin/udevadm settle --timeout=30".to_owned(),
        format!("/usr/bin/sfdisk --json {DISK}"),
        format!(
            "/usr/bin/mkfs.vfat -F 32 -n MARS-EFI -i {} {}",
            install.plan.body.esp_volume_id, names.esp
        ),
        format!(
            "/usr/bin/mount --types vfat --options umask=0077,nosuid,nodev,noexec {} {}",
            names.esp,
            work.join("esp").display()
        ),
    ]
}

fn golden_key_and_firmware_commands(names: &Names) -> Vec<String> {
    let dump = format!(
        "/usr/bin/cryptsetup luksDump --dump-json-metadata {}",
        names.root
    );
    vec![
        luks_format(names),
        luks_open(names),
        dump.clone(),
        format!("/usr/bin/cryptsetup luksUUID {}", names.root),
        dump.clone(),
        add_key(names),
        format!(
            "/usr/bin/systemd-cryptenroll --recovery-key --unlock-key-file=/dev/fd/3 {} \
             3<temporary_key",
            names.root
        ),
        format!(
            "/usr/bin/cryptsetup luksKillSlot --key-file /dev/fd/3 {} 31 3<passphrase",
            names.root
        ),
        dump,
        test_key(names, "passphrase"),
        test_key(names, "recovery_key"),
        test_key(names, "temporary_key"),
        create_entry(),
        "/usr/bin/efibootmgr --bootorder 0001,0000".to_owned(),
        "/usr/bin/efibootmgr --bootnext 0001".to_owned(),
    ]
}

#[test]
fn a_whole_disk_install_runs_exactly_these_commands() {
    let install = Install::new(|_, _, _, _| {});
    let recovery = install_everything(&install);
    let mut expected = golden_disk_commands(&install);
    expected.extend(golden_key_and_firmware_commands(&install.names));
    assert_eq!(install.calls_after_scans(), expected);
    assert_eq!(recovery.into_wire().expose(), RECOVERY_KEY);
}

#[test]
fn the_table_script_is_the_plan_and_nothing_else() {
    let install = Install::new(|_, _, _, _| {});
    drop(install_everything(&install));
    let sfdisk = install
        .ctx
        .runner
        .calls()
        .into_iter()
        .find(|call| call.command_line.contains("--wipe-partitions"))
        .unwrap();
    let esp = &install.plan.body.partitions[0];
    let root = &install.plan.body.partitions[1];
    assert_eq!(root.name, "mars-installing");
    assert_eq!(
        sfdisk.input.unwrap(),
        format!(
            "label: gpt\nunit: sectors\n\n\
             start={}, size={}, type={}, uuid={}, name=\"{}\"\n\
             start={}, size={}, type={}, uuid={}, name=\"mars-installing\", attrs=\"GUID:63\"\n",
            esp.start_bytes / 512,
            esp.size_bytes / 512,
            esp.type_guid.to_ascii_uppercase(),
            esp.partuuid.to_ascii_uppercase(),
            esp.name,
            root.start_bytes / 512,
            root.size_bytes / 512,
            root.type_guid.to_ascii_uppercase(),
            root.partuuid.to_ascii_uppercase(),
        )
    );
}

#[test]
fn secrets_travel_only_on_descriptors_and_never_in_arguments() {
    let install = Install::new(|_, _, _, _| {});
    let ctx = &install.ctx;
    let passphrase = LockedBytes::copy_of(PASSPHRASE).unwrap();
    runtime().block_on(async {
        let (partitioned, mut opened) = format_through(&install).await;
        enrol_keys(
            ctx,
            &partitioned.root.node,
            &mut opened.temporary_key,
            &passphrase,
            Some(COST),
        )
        .await
        .unwrap();
    });
    let calls = install.ctx.runner.calls();
    let passphrase_text = String::from_utf8_lossy(PASSPHRASE);
    for call in &calls {
        assert!(!call.command_line.contains(passphrase_text.as_ref()));
        assert!(!call.command_line.contains(RECOVERY_KEY));
        let named_fds = [ChildFd::Three, ChildFd::Four]
            .into_iter()
            .filter(|fd| call.command_line.contains(&fd.path()))
            .count();
        assert_eq!(named_fds, call.secrets.len(), "{}", call.command_line);
    }
    let enrol = calls
        .iter()
        .find(|call| call.command_line.contains("--recovery-key"))
        .unwrap();
    assert_eq!(enrol.secret_stdout, Some(SecretKind::RecoveryKey));
    assert_eq!(enrol.secrets, [(ChildFd::Three, SecretKind::TemporaryKey)]);
    let add = calls
        .iter()
        .find(|call| call.command_line.contains("luksAddKey"))
        .unwrap();
    assert_eq!(
        add.secrets,
        [
            (ChildFd::Three, SecretKind::TemporaryKey),
            (ChildFd::Four, SecretKind::Passphrase)
        ]
    );
}

fn failure_after_preflight(
    install: &Install,
    step: impl AsyncFnOnce(&Install, &mut mars_installd::steps::Prepared) -> StepError,
) -> StepError {
    runtime().block_on(async {
        let mut prepared = preflight(&install.ctx, &install.plan, &install.chosen)
            .await
            .unwrap();
        step(install, &mut prepared).await
    })
}

#[test]
fn preflight_refuses_a_disk_whose_table_changed_and_writes_nothing() {
    let install = Install::new(|_, _, fingerprint, _| {
        fingerprint.table_sha256 = "cd".repeat(32);
    });
    let error = runtime()
        .block_on(preflight(&install.ctx, &install.plan, &install.chosen))
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::DiskChanged);
    assert_eq!(error.disk_effect, DiskEffect::Untouched);
    assert!(install.writes().is_empty());
}

#[test]
fn a_failed_table_write_says_the_disk_was_erased() {
    let install = Install::new(|runner, _, _, _| {
        runner.complain(
            &format!("/usr/bin/sfdisk --lock=yes --wipe always --wipe-partitions always {DISK}"),
            1,
            "sfdisk: failed to write disklabel\n",
        );
    });
    let error = failure_after_preflight(&install, async |install, prepared| {
        let error = partition_whole_disk(
            &install.ctx,
            &install.plan,
            &install.chosen,
            &prepared.target,
            &mut prepared.ledger,
        )
        .await
        .err()
        .unwrap();
        prepared.ledger.told(Step::Partition, error)
    });
    assert_eq!(error.code, ErrorCode::ToolFailed);
    assert_eq!(error.disk_effect, unfinished());
    let detail = error.detail.unwrap();
    assert_eq!(detail.exit_code, Some(1));
    assert_eq!(detail.stderr_tail, ["sfdisk: failed to write disklabel"]);
}

#[test]
fn a_failed_wipe_is_already_an_erased_disk() {
    let install = Install::new(|runner, _, _, _| {
        runner.time_out("/usr/bin/wipefs --all --lock=yes /dev/nvme0n1p3");
    });
    let error = failure_after_preflight(&install, async |install, prepared| {
        let error = partition_whole_disk(
            &install.ctx,
            &install.plan,
            &install.chosen,
            &prepared.target,
            &mut prepared.ledger,
        )
        .await
        .err()
        .unwrap();
        prepared.ledger.told(Step::Partition, error)
    });
    assert_eq!(error.code, ErrorCode::ToolFailed);
    assert_eq!(error.disk_effect, unfinished());
    assert!(!install.writes().iter().any(|call| call.contains("sfdisk")));
}

#[test]
fn a_table_that_reads_back_other_than_planned_fails_the_verify() {
    let install = Install::new(|_, _, _, table| {
        let TableKind::Gpt(gpt) = &mut table.kind else {
            unreachable!()
        };
        gpt.entries[1].attributes = 0;
    });
    let error = failure_after_preflight(&install, async |install, prepared| {
        let error = partition_whole_disk(
            &install.ctx,
            &install.plan,
            &install.chosen,
            &prepared.target,
            &mut prepared.ledger,
        )
        .await
        .err()
        .unwrap();
        prepared.ledger.told(Step::Partition, error)
    });
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert_eq!(error.disk_effect, unfinished());
}

#[test]
fn a_failed_luks_format_leaves_an_unfinished_disk() {
    let install = Install::new(|runner, names, _, _| {
        runner.complain(&luks_format(names), 1, "Cannot format device.\n");
    });
    let error = failure_after_preflight(&install, async |install, prepared| {
        let partitioned = partition_whole_disk(
            &install.ctx,
            &install.plan,
            &install.chosen,
            &prepared.target,
            &mut prepared.ledger,
        )
        .await
        .unwrap();
        let inputs = FormatInputs {
            plan: &install.plan,
            partitioned: &partitioned,
            install_id: &prepared.install_id,
            firmware: &prepared.firmware,
            iso_build: "2026.12.10",
        };
        format_and_open(&install.ctx, &inputs).await.err().unwrap()
    });
    assert_eq!(error.code, ErrorCode::ToolFailed);
    assert_eq!(error.disk_effect, unfinished());
}

fn keys_outcome(install: &Install) -> (Result<(), StepError>, bool) {
    let passphrase = LockedBytes::copy_of(PASSPHRASE).unwrap();
    runtime().block_on(async {
        let ctx = &install.ctx;
        let (partitioned, mut opened) = format_through(install).await;
        let enrolled = enrol_keys(
            ctx,
            &partitioned.root.node,
            &mut opened.temporary_key,
            &passphrase,
            Some(COST),
        )
        .await;
        (enrolled.map(drop), opened.temporary_key.is_some())
    })
}

#[test]
fn a_failed_passphrase_slot_keeps_the_temporary_key_for_a_retry() {
    let install = Install::new(|runner, names, _, _| {
        runner.complain(&add_key(names), 1, "Not enough available memory.\n");
    });
    let (enrolled, key_kept) = keys_outcome(&install);
    assert_eq!(enrolled.unwrap_err().code, ErrorCode::ToolFailed);
    assert!(key_kept);
}

#[test]
fn a_temporary_slot_still_there_after_the_kill_is_a_hard_stop() {
    let install = Install::new(|runner, names, _, _| {
        let dump = format!(
            "/usr/bin/cryptsetup luksDump --dump-json-metadata {}",
            names.root
        );
        let fresh = luks_dump(&[("31", "pbkdf2")], false);
        runner.reply(&dump, 0, &fresh);
        runner.reply_then(&dump, 0, &fresh);
        runner.reply_then(
            &dump,
            0,
            &luks_dump(
                &[("0", "argon2id"), ("1", "pbkdf2"), ("31", "pbkdf2")],
                true,
            ),
        );
    });
    let (enrolled, key_kept) = keys_outcome(&install);
    let error = enrolled.unwrap_err();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert_eq!(error.disk_effect, unfinished());
    assert!(!key_kept);
}

#[test]
fn a_temporary_key_that_still_opens_the_volume_is_a_hard_stop() {
    let install = Install::new(|runner, names, _, _| {
        runner.reply(&test_key(names, "temporary_key"), 0, "");
    });
    let (enrolled, key_kept) = keys_outcome(&install);
    assert_eq!(enrolled.unwrap_err().code, ErrorCode::ToolFailed);
    assert!(!key_kept);
}

#[test]
fn the_final_key_check_rejects_every_header_but_passphrase_and_recovery() {
    let header = |slots: &[(&str, &str)], token: bool| {
        LuksHeader::parse(luks_dump(slots, token).as_bytes()).unwrap()
    };
    assert!(check_final_header(&header(&[("0", "argon2id"), ("1", "pbkdf2")], true)).is_ok());
    assert!(
        check_final_header(&header(
            &[("0", "argon2id"), ("1", "pbkdf2"), ("31", "pbkdf2")],
            true
        ))
        .is_err()
    );
    assert!(check_final_header(&header(&[("0", "pbkdf2"), ("1", "pbkdf2")], true)).is_err());
    assert!(check_final_header(&header(&[("0", "argon2id"), ("1", "pbkdf2")], false)).is_err());
    assert!(check_final_header(&header(&[("0", "argon2id"), ("2", "pbkdf2")], true)).is_err());
    assert!(
        LuksHeader::parse(
            br#"{"keyslots":{"32":{"kdf":{"type":"pbkdf2"}}},"tokens":{},"segments":{}}"#
        )
        .is_err()
    );
    assert!(
        LuksHeader::parse(
            br#"{"keyslots":{"+1":{"kdf":{"type":"pbkdf2"}}},"tokens":{},"segments":{}}"#
        )
        .is_err()
    );
    assert!(LuksHeader::parse(b"not json").is_err());
}

fn firmware_outcome(install: &Install, phase: Phase) -> Result<FirmwareEntry, StepError> {
    runtime().block_on(async {
        let ctx = &install.ctx;
        let (_, mut opened) = format_through(install).await;
        opened.journal.set_phase(phase).await.unwrap();
        add_firmware_entry(ctx, &mut opened.journal, &install.names.esp_partuuid).await
    })
}

#[test]
fn the_firmware_entry_waits_for_the_checks() {
    let install = Install::new(|_, _, _, _| {});
    let before = FirmwareSnapshot::take(&*install.efivars).unwrap();
    let error = firmware_outcome(&install, Phase::Formatted).err().unwrap();
    assert_eq!(error.code, ErrorCode::VerifyFailed);
    assert!(
        !install
            .writes()
            .iter()
            .any(|call| call.contains("efibootmgr"))
    );
    assert_eq!(FirmwareSnapshot::take(&*install.efivars).unwrap(), before);
}

#[test]
fn a_full_nvram_leaves_the_firmware_as_it_was_and_mars_on_the_removable_path() {
    let install = Install::new(|runner, _, _, _| {
        runner.complain(
            &create_entry(),
            5,
            "Could not prepare Boot variable: No space left on device\n",
        );
        runner.when_run(&create_entry(), Box::new(|| {}));
    });
    let before = FirmwareSnapshot::take(&*install.efivars).unwrap();
    let entry = firmware_outcome(&install, Phase::Checked).unwrap();
    let FirmwareEntry::RemovablePathOnly { refused } = entry else {
        panic!("the entry was written")
    };
    assert_eq!(refused.code, ErrorCode::ToolFailed);
    assert_eq!(FirmwareSnapshot::take(&*install.efivars).unwrap(), before);
}

#[test]
fn an_entry_left_by_a_failed_create_is_deleted_and_the_rest_restored() {
    let delete = "/usr/bin/efibootmgr --bootnum 0001 --delete-bootnum";
    let mut install = Install::new(|runner, _, _, _| {
        runner.complain(&create_entry(), 5, "Could not set BootOrder\n");
        runner.reply(delete, 0, "");
    });
    let store = Arc::clone(&install.efivars);
    install.ctx.runner.when_run(
        delete,
        Box::new(move || store.remove(&BootNumber(1).variable_name()).unwrap()),
    );
    let before = FirmwareSnapshot::take(&*install.efivars).unwrap();
    let entry = firmware_outcome(&install, Phase::Checked).unwrap();
    assert!(matches!(entry, FirmwareEntry::RemovablePathOnly { .. }));
    assert!(install.writes().contains(&delete.to_owned()));
    assert_eq!(FirmwareSnapshot::take(&*install.efivars).unwrap(), before);
}

#[test]
fn a_failed_restore_is_told_and_the_retry_restores_toward_the_first_snapshot() {
    let next = "/usr/bin/efibootmgr --bootnext 0001";
    let install = Install::new(|runner, _, _, _| {
        runner.complain(next, 1, "Could not set BootNext\n");
        runner.reply_then(next, 0, "");
    });
    let before = FirmwareSnapshot::take(&*install.efivars).unwrap();
    let ctx = &install.ctx;
    runtime().block_on(async {
        let (_, mut opened) = format_through(&install).await;
        opened.journal.set_phase(Phase::Checked).await.unwrap();
        let esp = &install.names.esp_partuuid;
        let failed = add_firmware_entry(ctx, &mut opened.journal, esp)
            .await
            .unwrap_err();
        assert_eq!(failed.code, ErrorCode::FirmwareRestoreFailed);
        assert_eq!(
            failed.disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![DiskChange::StartupOrderMayHaveChanged],
            }
        );
        assert_eq!(opened.journal.record().phase, Phase::EntryWriting);
        let retried = add_firmware_entry(ctx, &mut opened.journal, esp)
            .await
            .unwrap();
        assert!(matches!(retried, FirmwareEntry::Added(BootNumber(1))));
        assert_eq!(opened.journal.record().firmware.as_ref(), Some(&before));
    });
    let creates = install
        .writes()
        .iter()
        .filter(|call| **call == create_entry())
        .count();
    assert_eq!(creates, 1);
}

#[test]
fn a_whole_disk_plan_leaves_every_other_disk_alone() {
    let install = Install::new(|_, _, _, _| {});
    let passphrase = LockedBytes::copy_of(PASSPHRASE).unwrap();
    runtime().block_on(async {
        let ctx = &install.ctx;
        let (partitioned, mut opened) = format_through(&install).await;
        enrol_keys(
            ctx,
            &partitioned.root.node,
            &mut opened.temporary_key,
            &passphrase,
            Some(COST),
        )
        .await
        .unwrap();
    });
    let others = ["/dev/sda", "/dev/sdb", "/dev/vda", "/dev/mapper/data"];
    for write in install.writes() {
        assert!(
            !others
                .iter()
                .any(|other| write.split(' ').any(|arg| arg.starts_with(other))),
            "{write}"
        );
    }
}
