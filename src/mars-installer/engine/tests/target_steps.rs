#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

mod support;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use mars_install_proto::ErrorCode;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlannedPartition;
use mars_installd::runner::Effect;
use mars_installd::runner::FakeRunner;
use mars_installd::steps::Scope;
use mars_installd::steps::StepError;
use mars_installd::steps::boot_setup::BootSetup;
use mars_installd::steps::boot_setup::set_up_boot;
use mars_installd::steps::machine_packages::OfflineStore;
use mars_installd::steps::machine_packages::install_machine_packages;
use mars_installd::steps::machine_packages::pacman_conf;
use mars_installd::steps::target::CopilotDefault;
use mars_installd::steps::target::CopilotKey;
use mars_installd::steps::target::Encryption;
use mars_installd::steps::target::EspPlace;
use mars_installd::steps::target::FirstLogin;
use mars_installd::steps::target::InstallRun;
use mars_installd::steps::target::InstalledDisk;
use mars_installd::steps::target::Owner;
use mars_installd::steps::target::SwapFile;
use mars_installd::steps::target::TargetSystem;
use mars_installd::steps::target::ThemeChoice;
use mars_installd::steps::target::boot_files;
use tempfile::TempDir;

const ANY: Duration = Duration::from_secs(1);
const HOME: &str = "/home/alice";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn owner_of(path: &Path) -> Owner {
    let metadata = fs::metadata(path).unwrap();
    Owner {
        uid: metadata.uid(),
        gid: metadata.gid(),
    }
}

fn theme() -> ThemeChoice {
    ThemeChoice {
        scheme: "dark".to_owned(),
        accent: Some("violet".to_owned()),
    }
}

fn copilot_key() -> CopilotKey {
    CopilotKey {
        device: "AT Translated Set 2 keyboard".to_owned(),
        press: vec![42, 125, 110],
        holds: false,
        burst_ms: 12,
        default: CopilotDefault::Dictation,
    }
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn first_login_files_are_written_byte_for_byte() {
    let root = TempDir::new().unwrap();
    let target = TargetSystem::new(root.path().display().to_string());
    let theme = theme();
    let key = copilot_key();
    let first_login = FirstLogin {
        home: HOME,
        owner: owner_of(root.path()),
        zshrc: Some(b"zshrc"),
        theme: Some(&theme),
        copilot_key: Some(&key),
        secure_boot_after_first_start: true,
    };
    runtime()
        .block_on(target.place(first_login.entries()))
        .unwrap();
    let home = root.path().join("home/alice");
    let settings = home.join(".config/mars/settings.toml");
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "[theme]\nscheme = \"dark\"\naccent = \"violet\"\n\n[features]\noff = [\"dictation\"]\n"
    );
    let welcome = home.join(".local/state/mars/welcome.json");
    assert_eq!(fs::read(&welcome).unwrap(), b"{\"stage\":\"first\"}\n");
    let copilot = home.join(".local/state/mars/copilot-key.json");
    assert_eq!(
        fs::read_to_string(&copilot).unwrap(),
        "{\"version\":1,\"device\":\"AT Translated Set 2 keyboard\",\"press\":[42,125,110],\"holds\":false,\"burst_ms\":12,\"default\":\"dictation\"}\n"
    );
    let zshrc = home.join(".zshrc");
    assert_eq!(fs::read(&zshrc).unwrap(), b"zshrc");
    for file in [&settings, &welcome, &copilot, &zshrc] {
        assert_eq!(mode_of(file), 0o644, "{}", file.display());
    }
    for folder in [
        ".config",
        ".config/mars",
        ".local",
        ".local/state",
        ".local/state/mars",
    ] {
        assert_eq!(mode_of(&home.join(folder)), 0o755, "{folder}");
    }
    let leftovers: Vec<_> = fs::read_dir(home.join(".local/state/mars"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().ends_with(".mars-new"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_no_to_secure_boot_hides_its_welcome_row() {
    let root = TempDir::new().unwrap();
    let target = TargetSystem::new(root.path().display().to_string());
    let first_login = FirstLogin {
        home: HOME,
        owner: owner_of(root.path()),
        zshrc: None,
        theme: None,
        copilot_key: None,
        secure_boot_after_first_start: false,
    };
    runtime()
        .block_on(target.place(first_login.entries()))
        .unwrap();
    let welcome = root
        .path()
        .join("home/alice/.local/state/mars/welcome.json");
    assert_eq!(
        fs::read_to_string(welcome).unwrap(),
        "{\"stage\":\"first\",\"hidden\":[\"secureboot\"]}\n"
    );
}

#[test]
fn placing_again_without_a_copilot_key_removes_the_old_record() {
    let root = TempDir::new().unwrap();
    let target = TargetSystem::new(root.path().display().to_string());
    let theme = theme();
    let key = copilot_key();
    let owner = owner_of(root.path());
    let runtime = runtime();
    let with_key = FirstLogin {
        home: HOME,
        owner,
        zshrc: None,
        theme: Some(&theme),
        copilot_key: Some(&key),
        secure_boot_after_first_start: true,
    };
    runtime.block_on(target.place(with_key.entries())).unwrap();
    let without_key = FirstLogin {
        copilot_key: None,
        ..with_key
    };
    runtime
        .block_on(target.place(without_key.entries()))
        .unwrap();
    assert!(
        !root
            .path()
            .join("home/alice/.local/state/mars/copilot-key.json")
            .exists()
    );
}

#[test]
fn placing_never_follows_a_link_out_of_the_target() {
    let root = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    fs::create_dir_all(root.path().join("home/alice")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), root.path().join("home/alice/.config")).unwrap();
    let target = TargetSystem::new(root.path().display().to_string());
    let theme = theme();
    let first_login = FirstLogin {
        home: HOME,
        owner: owner_of(root.path()),
        zshrc: None,
        theme: Some(&theme),
        copilot_key: None,
        secure_boot_after_first_start: true,
    };
    assert!(
        runtime()
            .block_on(target.place(first_login.entries()))
            .is_err()
    );
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

struct PackageRun {
    root: TempDir,
    run: TempDir,
    store: TempDir,
    work: TempDir,
}

impl PackageRun {
    fn new(sig_level: &str) -> Self {
        let packages = Self {
            root: TempDir::new().unwrap(),
            run: TempDir::new().unwrap(),
            store: TempDir::new().unwrap(),
            work: TempDir::new().unwrap(),
        };
        fs::create_dir_all(packages.root.path().join("etc")).unwrap();
        fs::create_dir_all(packages.root.path().join("mnt")).unwrap();
        fs::write(
            packages.root.path().join("etc/pacman.conf"),
            format!("[options]\nSigLevel = {sig_level}\n"),
        )
        .unwrap();
        packages
    }

    fn target(&self) -> TargetSystem {
        TargetSystem::new(self.root.path().display().to_string())
    }

    fn install_run(&self) -> InstallRun {
        InstallRun {
            folder: self.run.path().display().to_string(),
        }
    }

    fn offline_store(&self) -> OfflineStore {
        OfflineStore {
            folder: self.store.path().to_owned(),
            repository: OfflineStore::LIVE_REPOSITORY.to_owned(),
        }
    }

    fn expected_lines(&self) -> Vec<String> {
        let target = self.target();
        let run = self.install_run();
        let config = run.path("pacman.conf");
        let [init, populate] = keyring_lines(&target);
        vec![
            init,
            populate,
            format!(
                "/usr/bin/mount --bind --options ro {} {}",
                self.store.path().display(),
                target.host_path("/mnt")
            ),
            target
                .chrooted(
                    "/usr/bin/pacman",
                    &[
                        "--config",
                        &config,
                        "-Sy",
                        "--needed",
                        "--noconfirm",
                        "--",
                        "mesa",
                        "vulkan-intel",
                    ],
                    ANY,
                )
                .to_string(),
            format!("/usr/bin/umount {}", target.host_path("/mnt")),
            target
                .chrooted(
                    "/usr/bin/pacman",
                    &["-Q", "--", "mesa", "vulkan-intel"],
                    ANY,
                )
                .to_string(),
            target
                .chrooted("/usr/bin/pacman", &["-Dk"], ANY)
                .to_string(),
            target
                .chrooted("/usr/lib/systemd/systemd-update-done", &[], ANY)
                .to_string(),
        ]
    }

    fn runner(&self) -> FakeRunner {
        let mut runner = FakeRunner::default();
        for line in self.expected_lines() {
            runner.reply(&line, 0, "");
        }
        let database = self.root.path().join("var/lib/pacman/sync");
        runner.when_run(
            &self.expected_lines()[3],
            Box::new(move || {
                fs::create_dir_all(&database).unwrap();
                fs::write(database.join("mars-machine.db"), "db").unwrap();
            }),
        );
        runner
    }

    fn install(
        &self,
        runner: FakeRunner,
        packages: &[String],
    ) -> (FakeRunner, Result<(), StepError>) {
        let context = support::context(runner, None, self.work.path());
        let result = runtime().block_on(install_machine_packages(
            &context,
            &self.target(),
            &self.install_run(),
            &self.offline_store(),
            packages,
        ));
        (context.runner, result)
    }
}

fn keyring_lines(target: &TargetSystem) -> [String; 2] {
    ["--init", "--populate"].map(|step| {
        target
            .chrooted("/usr/bin/pacman-key", &[step], ANY)
            .to_string()
    })
}

fn hardware_packages() -> Vec<String> {
    vec!["mesa".to_owned(), "vulkan-intel".to_owned()]
}

#[test]
fn machine_packages_install_from_the_store_with_signatures_on() {
    let packages = PackageRun::new("Required DatabaseOptional");
    let (runner, result) = packages.install(packages.runner(), &hardware_packages());
    result.unwrap();
    assert_eq!(runner.command_lines(), packages.expected_lines());
    let run = packages.install_run();
    assert_eq!(
        fs::read_to_string(run.path("pacman.conf")).unwrap(),
        format!(
            "[options]\nHookDir = /etc/pacman.d/hooks/\nHookDir = {}/\nCacheDir = /mnt/\nArchitecture = auto\nCheckSpace\nSigLevel = Required DatabaseOptional\nLocalFileSigLevel = Required\n\n[mars-machine]\nSigLevel = PackageRequired DatabaseNever\nServer = file:///mnt\n",
            run.path("hooks")
        )
    );
    assert_eq!(
        fs::read_to_string(run.path("pacman.conf")).unwrap(),
        pacman_conf(&run, "mars-machine")
    );
    for hook in [
        "60-mkinitcpio-remove.hook",
        "90-mkinitcpio-install.hook",
        "00-mars-undo-prepare.hook",
        "00-mars-undo-note-removals.hook",
        "zzz-mars-undo-arm.hook",
        "zzz-mars-undo-held.hook",
    ] {
        let mask = Path::new(&run.path("hooks")).join(hook);
        assert_eq!(
            fs::read_link(mask).unwrap(),
            Path::new("/dev/null"),
            "{hook}"
        );
    }
    assert!(
        !packages
            .root
            .path()
            .join("var/lib/pacman/sync/mars-machine.db")
            .exists()
    );
    let effects: Vec<Effect> = runner.calls().iter().map(|call| call.effect).collect();
    assert_eq!(
        effects,
        [
            Effect::Writes,
            Effect::Writes,
            Effect::Writes,
            Effect::Writes,
            Effect::Writes,
            Effect::Reads,
            Effect::Reads,
            Effect::Writes
        ]
    );
}

#[test]
fn a_failed_package_install_still_unbinds_the_store() {
    let packages = PackageRun::new("Required DatabaseOptional");
    let mut runner = packages.runner();
    let install_line = packages.expected_lines()[3].clone();
    runner.complain(&install_line, 1, "error: failed to commit transaction");
    let (runner, result) = packages.install(runner, &hardware_packages());
    assert!(matches!(result.unwrap_err().code, ErrorCode::ToolFailed));
    assert_eq!(runner.command_lines(), packages.expected_lines()[..5]);
}

#[test]
fn no_machine_packages_binds_nothing_and_still_checks() {
    let packages = PackageRun::new("Required DatabaseOptional");
    let target = packages.target();
    let mut runner = FakeRunner::default();
    let [init, populate] = keyring_lines(&target);
    let expected = [
        init,
        populate,
        target
            .chrooted("/usr/bin/pacman", &["-Dk"], ANY)
            .to_string(),
        target
            .chrooted("/usr/lib/systemd/systemd-update-done", &[], ANY)
            .to_string(),
    ];
    for line in &expected {
        runner.reply(line, 0, "");
    }
    let (runner, result) = packages.install(runner, &[]);
    result.unwrap();
    assert_eq!(runner.command_lines(), expected);
}

#[test]
fn a_store_folder_the_image_already_uses_is_refused_before_binding() {
    let packages = PackageRun::new("Required DatabaseOptional");
    fs::write(packages.root.path().join("mnt/left-over"), "x").unwrap();
    let (runner, result) = packages.install(packages.runner(), &hardware_packages());
    assert!(matches!(result.unwrap_err().code, ErrorCode::ImageDamaged));
    assert!(runner.calls().is_empty());
}

#[test]
fn an_installed_pacman_conf_that_skips_signatures_fails() {
    let packages = PackageRun::new("Never");
    let (_, result) = packages.install(packages.runner(), &hardware_packages());
    assert!(matches!(result.unwrap_err().code, ErrorCode::VerifyFailed));
}

#[test]
fn a_package_name_pacman_would_read_as_an_option_is_refused() {
    let packages = PackageRun::new("Required");
    let (runner, result) = packages.install(packages.runner(), &["--overwrite=*".to_owned()]);
    assert!(matches!(result.unwrap_err().code, ErrorCode::ImageDamaged));
    assert!(runner.calls().is_empty());
}

fn whole_disk() -> InstalledDisk {
    let partition = |number: u32, role: PartitionRole, partuuid: &str| PlannedPartition {
        number,
        role,
        start_bytes: u64::from(number) * 1024 * 1024,
        size_bytes: 1024 * 1024,
        type_guid: "c12a7328-f81f-11d2-ba4b-00a0c93ec93b".to_owned(),
        name: "mars-installing".to_owned(),
        partuuid: partuuid.to_owned(),
        no_auto: false,
    };
    InstalledDisk {
        disk_path: "/dev/nvme0n1".to_owned(),
        logical_sector_bytes: 512,
        boot: partition(
            1,
            PartitionRole::Esp,
            "0e5b7a10-1111-4a2b-8c3d-000000000001",
        ),
        root: partition(
            2,
            PartitionRole::Root,
            "0e5b7a10-2222-4a2b-8c3d-000000000002",
        ),
        encryption: Encryption::Luks {
            uuid: "5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de".to_owned(),
        },
        esp: EspPlace::Ours,
        kept: Vec::new(),
        shrink: None,
    }
}

struct BootRun {
    root: TempDir,
    work: TempDir,
}

impl BootRun {
    fn new(splash: &str) -> Self {
        let boot = Self {
            root: TempDir::new().unwrap(),
            work: TempDir::new().unwrap(),
        };
        boot.put(
            boot_files::SBCTL_CONF,
            "keydir: /var/lib/mars-boot/sbctl/keys\nguid: /var/lib/mars-boot/sbctl/GUID\n",
        );
        boot.put(boot_files::PLYMOUTHD_CONF, splash);
        boot.put("/usr/lib/modules/6.18.1-zen1-1-zen/pkgbase", "linux-zen\n");
        boot.put("/usr/lib/modules/6.18.1-zen1-1-zen/vmlinuz", "kernel image");
        boot.put("/etc/crypttab.initramfs", "root UUID=old none luks\n");
        fs::create_dir_all(boot.root.path().join("efi")).unwrap();
        fs::create_dir_all(boot.root.path().join("boot")).unwrap();
        boot
    }

    fn put(&self, path: &str, contents: &str) {
        let host = self.root.path().join(path.trim_start_matches('/'));
        fs::create_dir_all(host.parent().unwrap()).unwrap();
        fs::write(host, contents).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.path().join(path.trim_start_matches('/'))).unwrap()
    }

    fn target(&self) -> TargetSystem {
        TargetSystem::new(self.root.path().display().to_string())
    }

    fn expected_lines(&self, swap: SwapFile) -> Vec<String> {
        let target = self.target();
        let sbctl = |args: &[&str]| target.chrooted("/usr/bin/sbctl", args, ANY).to_string();
        vec![
            sbctl(&["create-keys"]),
            sbctl(&[
                "sign",
                "-s",
                "-o",
                "/usr/lib/systemd/boot/efi/systemd-bootx64.efi.signed",
                "/usr/lib/systemd/boot/efi/systemd-bootx64.efi",
            ]),
            target
                .chrooted(
                    "/usr/bin/bootctl",
                    &["install", "--no-variables", "--esp-path=/efi"],
                    ANY,
                )
                .to_string(),
            target
                .chrooted("/usr/bin/mkinitcpio", &["-p", "linux-zen"], ANY)
                .to_string(),
            sbctl(&["sign", "-s", "/efi/EFI/mars/mars.efi"]),
            format!(
                "/usr/bin/btrfs filesystem mkswapfile --size {} {}",
                swap.bytes,
                target.host_path("/swap/swapfile")
            ),
        ]
    }

    fn runner(&self, swap: SwapFile) -> FakeRunner {
        let expected = self.expected_lines(swap);
        let mut runner = FakeRunner::default();
        for line in &expected {
            runner.reply(line, 0, "");
        }
        let keys = self.root.path().join("var/lib/mars-boot/sbctl/keys/db");
        runner.when_run(
            &expected[0],
            Box::new(move || {
                fs::create_dir_all(&keys).unwrap();
                fs::write(keys.join("db.key"), "key").unwrap();
                fs::write(keys.join("db.pem"), "pem").unwrap();
            }),
        );
        runner
    }

    fn set_up(
        &self,
        runner: FakeRunner,
        swap: Option<SwapFile>,
    ) -> (FakeRunner, Result<(), StepError>) {
        self.set_up_in(runner, swap, Scope::Fresh)
    }

    fn set_up_in(
        &self,
        runner: FakeRunner,
        swap: Option<SwapFile>,
        scope: Scope,
    ) -> (FakeRunner, Result<(), StepError>) {
        let context = support::context(runner, None, self.work.path());
        let disk = whole_disk();
        let setup = BootSetup {
            disk: &disk,
            swap,
            scope,
        };
        let result = runtime().block_on(set_up_boot(&context, &self.target(), &setup));
        (context.runner, result)
    }
}

const IMAGE_SPLASH: &str = "[Daemon]\nTheme=mars\nShowDelay=0\n";

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn boot_setup_runs_the_whole_disk_sequence_and_writes_its_files() {
    let boot = BootRun::new(IMAGE_SPLASH);
    let swap = SwapFile {
        bytes: 4 * 1024 * 1024 * 1024,
    };
    let (runner, result) = boot.set_up(boot.runner(swap), Some(swap));
    result.unwrap();
    assert_eq!(runner.command_lines(), boot.expected_lines(swap));
    let disk = whole_disk();
    assert_eq!(
        boot.read("/etc/kernel/cmdline"),
        "rd.luks.name=5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de=root rd.luks.options=5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de=tries=0 root=/dev/mapper/root rootflags=subvol=@ rw systemd.gpt_auto=0 rd.systemd.gpt_auto=0 quiet splash\n"
    );
    assert_eq!(
        boot.read("/etc/kernel/cmdline"),
        format!("{}\n", disk.kernel_cmdline())
    );
    assert!(!boot.root.path().join("etc/crypttab.initramfs").exists());
    assert_eq!(
        boot.read("/etc/mkinitcpio.conf.d/10-mars-install.conf"),
        "HOOKS=(base systemd plymouth autodetect microcode modconf kms keyboard sd-vconsole block sd-encrypt mars-undo filesystems fsck)\n"
    );
    assert_eq!(
        boot.read("/etc/mkinitcpio.d/linux-zen.preset"),
        "ALL_kver=\"/boot/vmlinuz-linux-zen\"\nPRESETS=('default')\ndefault_uki=\"/efi/EFI/mars/mars.efi\"\n"
    );
    assert_eq!(boot.read("/boot/vmlinuz-linux-zen"), "kernel image");
    assert_eq!(
        boot.read("/etc/plymouth/plymouthd.conf"),
        "[Daemon]\nTheme=mars\nShowDelay=0\nDeviceScale=1\n"
    );
    assert_eq!(
        boot.read("/efi/loader/loader.conf"),
        "timeout 0\neditor no\n"
    );
    assert_eq!(
        boot.read("/efi/loader/entries/mars.conf"),
        "title Mars\nsort-key mars-1\nuki /EFI/mars/mars.efi\n"
    );
    assert_eq!(mode_of(&boot.root.path().join("etc/kernel/cmdline")), 0o644);
}

#[test]
fn boot_setup_refuses_a_splash_that_is_not_mars_before_writing_any_file() {
    let boot = BootRun::new("[Daemon]\nTheme=spinner\n");
    let swap = SwapFile { bytes: 4096 };
    let (runner, result) = boot.set_up(boot.runner(swap), None);
    assert!(matches!(result.unwrap_err().code, ErrorCode::ImageDamaged));
    assert_eq!(runner.command_lines(), boot.expected_lines(swap)[..1]);
    assert_eq!(
        boot.read("/etc/plymouth/plymouthd.conf"),
        "[Daemon]\nTheme=spinner\n"
    );
    assert!(!boot.root.path().join("etc/kernel/cmdline").exists());
}

#[test]
fn boot_setup_refuses_signing_keys_that_sbctl_did_not_make() {
    let boot = BootRun::new(IMAGE_SPLASH);
    let swap = SwapFile { bytes: 4096 };
    let mut runner = FakeRunner::default();
    runner.reply(&boot.expected_lines(swap)[0], 0, "");
    let (runner, result) = boot.set_up(runner, None);
    assert!(matches!(result.unwrap_err().code, ErrorCode::VerifyFailed));
    assert_eq!(runner.command_lines(), boot.expected_lines(swap)[..1]);
}

#[test]
fn boot_setup_refuses_signing_keys_kept_outside_boot_state() {
    let boot = BootRun::new(IMAGE_SPLASH);
    boot.put(boot_files::SBCTL_CONF, "keydir: /var/lib/sbctl/keys\n");
    let (runner, result) = boot.set_up(FakeRunner::default(), None);
    assert!(matches!(result.unwrap_err().code, ErrorCode::VerifyFailed));
    assert!(runner.calls().is_empty());
}

impl BootRun {
    fn put_kernel(&self, version: &str, package: &str) {
        self.put(
            &format!("/usr/lib/modules/{version}/pkgbase"),
            &format!("{package}\n"),
        );
        self.put(
            &format!("/usr/lib/modules/{version}/vmlinuz"),
            "kernel image",
        );
        let pkgver = version.replace('-', ".");
        self.put(
            &format!("/var/lib/pacman/local/{package}-{pkgver}-1/files"),
            &format!("%FILES%\nusr/\nusr/lib/modules/{version}/vmlinuz\n"),
        );
    }

    fn used_system() -> Self {
        let boot = Self::new("[Daemon]\nTheme=spinner\n");
        boot.put_kernel("6.18.1-zen1-1-zen", "linux-zen");
        boot.put_kernel("6.12.9-1-lts", "linux-lts");
        boot.put("/usr/lib/modules/6.18.0-zen1-1-zen/pkgbase", "linux-zen\n");
        boot.put(
            "/usr/lib/modules/6.18.0-zen1-1-zen/vmlinuz",
            "kept by the modules hook",
        );
        boot.put(
            "/etc/mkinitcpio.d/linux-lts.preset",
            "ALL_kver=\"/boot/vmlinuz-linux-lts\"\nPRESETS=('default' 'fallback')\n",
        );
        boot.put(
            "/efi/loader/entries/mars+2-1.conf",
            "title Mars\nsort-key mars-1\nuki /EFI/mars/mars.efi\n",
        );
        boot.put(
            "/efi/loader/entries/mars-undo-12.conf",
            "title Undo\nsort-key mars-2-undo\nuki /EFI/mars/undo-12.efi\n",
        );
        boot
    }

    fn repair_lines(&self) -> Vec<String> {
        let mut lines = self.expected_lines(SwapFile { bytes: 0 });
        lines.pop();
        lines
    }
}

#[test]
fn repair_can_not_tell_the_kernel_apart_without_mars_s_preset() {
    let boot = BootRun::used_system();
    let (runner, result) = boot.set_up_in(boot.runner(SwapFile { bytes: 0 }), None, Scope::Repair);
    assert!(matches!(result.unwrap_err().code, ErrorCode::VerifyFailed));
    assert_eq!(runner.command_lines(), boot.repair_lines()[..1]);
}

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn repair_rewrites_the_counted_main_entry_and_leaves_a_chosen_splash() {
    let boot = BootRun::used_system();
    boot.put(
        "/etc/mkinitcpio.d/linux-zen.preset",
        "ALL_kver=\"/boot/vmlinuz-linux-zen\"\nPRESETS=('default')\ndefault_uki=\"/efi/EFI/mars/mars.efi\"\n",
    );
    boot.put("/efi/loader/entries/mars+2-1.conf", "title Broken\n");
    let (runner, result) = boot.set_up_in(boot.runner(SwapFile { bytes: 0 }), None, Scope::Repair);
    result.unwrap();
    assert_eq!(runner.command_lines(), boot.repair_lines());
    assert_eq!(
        boot.read("/efi/loader/entries/mars+2-1.conf"),
        "title Mars\nsort-key mars-1\nuki /EFI/mars/mars.efi\n"
    );
    assert!(
        !boot
            .root
            .path()
            .join("efi/loader/entries/mars.conf")
            .exists()
    );
    assert!(
        boot.root
            .path()
            .join("efi/loader/entries/mars-undo-12.conf")
            .exists()
    );
    assert_eq!(
        boot.read("/etc/plymouth/plymouthd.conf"),
        "[Daemon]\nTheme=spinner\n"
    );
    assert_eq!(boot.read("/boot/vmlinuz-linux-zen"), "kernel image");
}
