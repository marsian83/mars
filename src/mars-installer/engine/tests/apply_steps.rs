#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

mod support;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::chown;
use std::path::Path;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlannedPartition;
use mars_install_proto::Secret;
use mars_installd::runner::ChildFd;
use mars_installd::runner::FakeRunner;
use mars_installd::runner::LockedBytes;
use mars_installd::runner::SecretKind;
use mars_installd::steps::StepError;
use mars_installd::steps::apply::Applied;
use mars_installd::steps::apply::InstallAnswers;
use mars_installd::steps::apply::apply_answers;
use mars_installd::steps::target::Account;
use mars_installd::steps::target::CopilotDefault;
use mars_installd::steps::target::CopilotKey;
use mars_installd::steps::target::Encryption;
use mars_installd::steps::target::EspPlace;
use mars_installd::steps::target::HardwareClock;
use mars_installd::steps::target::InstalledDisk;
use mars_installd::steps::target::Keyboard;
use mars_installd::steps::target::StateSeed;
use mars_installd::steps::target::TargetSystem;
use mars_installd::steps::target::ThemeChoice;
use mars_installd::steps::target::mount_target;
use mars_installd::steps::target::release_target;
use tempfile::TempDir;

const ANY: Duration = Duration::from_secs(1);
const LUKS_UUID: &str = "5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de";
const ESP_PARTUUID: &str = "0e5b7a10-1111-4a2b-8c3d-000000000001";
const ROOT_PARTUUID: &str = "0e5b7a10-2222-4a2b-8c3d-000000000002";
const IMAGE_PASSWD: &str =
    "root:x:0:0::/root:/usr/bin/bash\nmars:x:1000:1000::/home/mars:/usr/bin/zsh\n";
const IMAGE_GROUP: &str = "root:x:0:root\nwheel:x:998:mars\ninput:x:997:\nmars:x:1000:\n";
const ALICE_PASSWD: &str = "alice:x:1000:1000:Alice Example:/home/alice:/usr/bin/zsh\n";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn disk(encryption: Encryption) -> InstalledDisk {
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
        boot: partition(1, PartitionRole::Esp, ESP_PARTUUID),
        root: partition(2, PartitionRole::Root, ROOT_PARTUUID),
        encryption,
        esp: EspPlace::Ours,
        kept: Vec::new(),
        shrink: None,
    }
}

fn encrypted() -> InstalledDisk {
    disk(Encryption::Luks {
        uuid: LUKS_UUID.to_owned(),
    })
}

fn findmnt(query: &[&str]) -> String {
    let mut line = "/usr/bin/findmnt --list --noheadings --output TARGET".to_owned();
    for arg in query {
        line.push(' ');
        line.push_str(arg);
    }
    line
}

fn mount_lines(root: &str) -> Vec<String> {
    let btrfs = |subvolume: &str, at: &str| {
        format!(
            "/usr/bin/mount --types btrfs --options noatime,compress=zstd:1,subvol={subvolume} /dev/mapper/root {root}{at}"
        )
    };
    vec![
        btrfs("@", ""),
        btrfs("@home", "/home"),
        btrfs("@snapshots", "/.snapshots"),
        btrfs("@log", "/var/log"),
        btrfs("@cache", "/var/cache"),
        btrfs("@swap", "/swap"),
        btrfs("@boot-state", "/var/lib/mars-boot"),
        format!(
            "/usr/bin/mount --types vfat --options umask=0077 /dev/disk/by-partuuid/{ESP_PARTUUID} {root}/efi"
        ),
    ]
}

#[test]
fn the_target_is_mounted_as_its_fstab_says() {
    let work = TempDir::new().unwrap();
    let root = work.path().join("target").display().to_string();
    let mut runner = FakeRunner::default();
    runner.reply(&findmnt(&["--mountpoint", &root]), 1, "");
    let mounts = mount_lines(&root);
    for line in &mounts {
        runner.reply(line, 0, "");
    }
    let context = support::context(runner, None, work.path());
    let target = runtime()
        .block_on(mount_target(&context, &encrypted()))
        .unwrap();
    assert_eq!(target.root(), root);
    let mut expected = vec![findmnt(&["--mountpoint", &root])];
    expected.extend(mounts);
    assert_eq!(context.runner.command_lines(), expected);
}

#[test]
fn a_target_left_mounted_by_an_earlier_try_is_unmounted_first() {
    let work = TempDir::new().unwrap();
    let root = work.path().join("target").display().to_string();
    let mut runner = FakeRunner::default();
    runner.reply(&findmnt(&["--mountpoint", &root]), 0, &format!("{root}\n"));
    let unmount = format!("/usr/bin/umount --recursive {root}");
    runner.reply(&unmount, 0, "");
    for line in mount_lines(&root) {
        runner.reply(&line, 0, "");
    }
    let context = support::context(runner, None, work.path());
    runtime()
        .block_on(mount_target(&context, &encrypted()))
        .unwrap();
    assert_eq!(context.runner.command_lines()[1], unmount);
}

#[test]
fn findmnt_output_that_is_not_a_path_fails_closed() {
    let work = TempDir::new().unwrap();
    let root = work.path().join("target").display().to_string();
    let mut runner = FakeRunner::default();
    runner.reply(&findmnt(&["--mountpoint", &root]), 0, "garbage\n");
    let context = support::context(runner, None, work.path());
    let failed = runtime()
        .block_on(mount_target(&context, &encrypted()))
        .unwrap_err();
    assert!(matches!(failed.code, ErrorCode::ToolFailed));
    assert_eq!(context.runner.command_lines().len(), 1);
}

#[test]
fn release_unmounts_every_mount_of_our_devices_outermost_first() {
    let work = TempDir::new().unwrap();
    let plain = disk(Encryption::Off);
    let root_source = format!("/dev/disk/by-partuuid/{ROOT_PARTUUID}");
    let esp_source = format!("/dev/disk/by-partuuid/{ESP_PARTUUID}");
    let mut runner = FakeRunner::default();
    let root_query = findmnt(&["--source", &root_source]);
    runner.reply_then(
        &root_query,
        0,
        "/run/mars-install/target/home\n/run/mars-install/target\n",
    );
    runner.reply_then(&root_query, 0, "/run/mars-install/top-level\n");
    runner.reply_then(&root_query, 1, "");
    runner.reply(&findmnt(&["--source", &esp_source]), 1, "");
    runner.reply(
        "/usr/bin/umount --recursive /run/mars-install/target",
        0,
        "",
    );
    runner.reply(
        "/usr/bin/umount --recursive /run/mars-install/top-level",
        0,
        "",
    );
    let context = support::context(runner, None, work.path());
    runtime()
        .block_on(release_target(&context, &plain, &effect()))
        .unwrap();
    assert_eq!(
        context.runner.command_lines(),
        [
            root_query.clone(),
            "/usr/bin/umount --recursive /run/mars-install/target".to_owned(),
            root_query.clone(),
            "/usr/bin/umount --recursive /run/mars-install/top-level".to_owned(),
            root_query,
            findmnt(&["--source", &esp_source]),
        ]
    );
}

#[test]
fn release_never_closes_a_mapper_that_is_not_this_install() {
    let work = TempDir::new().unwrap();
    let mut runner = FakeRunner::default();
    runner.reply(&findmnt(&["--source", "/dev/mapper/root"]), 1, "");
    runner.reply(
        &findmnt(&["--source", &format!("/dev/disk/by-partuuid/{ESP_PARTUUID}")]),
        1,
        "",
    );
    runner.reply(
        "/usr/bin/dmsetup info -c --noheadings -o uuid root",
        0,
        "CRYPT-LUKS2-00000000000040008000000000000000-root\n",
    );
    let context = support::context(runner, None, work.path());
    let failed = runtime()
        .block_on(release_target(&context, &encrypted(), &effect()))
        .unwrap_err();
    assert!(matches!(failed.code, ErrorCode::ToolFailed));
    assert!(
        context
            .runner
            .command_lines()
            .iter()
            .all(|line| !line.starts_with("/usr/bin/cryptsetup"))
    );
}

fn effect() -> DiskEffect {
    DiskEffect::unfinished(Vec::new())
}

fn answers() -> InstallAnswers {
    InstallAnswers {
        hostname: "mars-laptop".to_owned(),
        locale: "de_DE.UTF-8".to_owned(),
        keyboard: Keyboard {
            console_keymap: "de-latin1".to_owned(),
            xkb_layout: "de".to_owned(),
            xkb_model: String::new(),
            xkb_variant: "nodeadkeys".to_owned(),
            xkb_options: String::new(),
        },
        timezone: "Europe/Berlin".to_owned(),
        account: Account {
            username: "alice".to_owned(),
            full_name: "Alice Example".to_owned(),
        },
        theme: Some(ThemeChoice {
            scheme: "nord".to_owned(),
            accent: None,
        }),
        wifi_profile: None,
        copilot_key: Some(CopilotKey {
            device: "at-translated-set-2-keyboard".to_owned(),
            press: vec![125, 42, 193],
            holds: true,
            burst_ms: 3,
            default: CopilotDefault::RightCtrl,
        }),
        hardware_clock: HardwareClock::Local,
        secure_boot_after_first_start: true,
        state_seed: StateSeed::on_the_medium(),
    }
}

struct ApplyRun {
    root: TempDir,
    work: TempDir,
    seed: TempDir,
}

impl ApplyRun {
    fn new() -> Self {
        let run = Self {
            root: TempDir::new().unwrap(),
            work: TempDir::new().unwrap(),
            seed: TempDir::new().unwrap(),
        };
        let models = run.seed.path().join("mars/models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("model.onnx"), "weights").unwrap();
        run.put("/etc/passwd", IMAGE_PASSWD);
        run.put("/etc/group", IMAGE_GROUP);
        run.put(
            "/etc/locale.gen",
            "#de_DE.UTF-8 UTF-8\n#de_DE ISO-8859-1\n#en_US.UTF-8 UTF-8\n",
        );
        run.put("/usr/share/zoneinfo/Europe/Berlin", "TZif");
        run.put("/usr/share/mars/zsh/user-zshrc", "mars zshrc");
        run.put("/home/mars/.config/mars/settings.toml", "live");
        for folder in ["var/lib/mars-tripwire", "home"] {
            fs::create_dir_all(run.root.path().join(folder)).unwrap();
        }
        run.put("/var/lib/mars-tripwire/known.json", "{}");
        run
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

    fn password_call_key(&self) -> String {
        let password = LockedBytes::copy_of(b"alice:hunter2\n").unwrap();
        self.target()
            .chrooted_write(
                "/usr/bin/sh",
                &["-c", r#"exec "$1" <&3"#, "sh", "/usr/bin/chpasswd"],
                ANY,
            )
            .with_secret(ChildFd::Three, SecretKind::AccountPassword, &password)
            .script_key()
    }

    fn expected_lines(&self) -> Vec<String> {
        let target = self.target();
        let chrooted =
            |program: &str, args: &[&str]| target.chrooted(program, args, ANY).to_string();
        vec![
            chrooted("/usr/bin/locale-gen", &[]),
            chrooted("/usr/bin/userdel", &["--remove", "mars"]),
            chrooted(
                "/usr/bin/useradd",
                &[
                    "--create-home",
                    "--groups",
                    "wheel,input",
                    "--shell",
                    "/usr/bin/zsh",
                    "--comment",
                    "Alice Example",
                    "alice",
                ],
            ),
            chrooted(
                "/usr/bin/sh",
                &["-c", r#"exec "$1" <&3"#, "sh", "/usr/bin/chpasswd"],
            ),
            chrooted("/usr/bin/passwd", &["--lock", "root"]),
            chrooted(
                "/usr/bin/findmnt",
                &["--verify", "--tab-file", "/etc/fstab"],
            ),
        ]
    }

    fn runner(&self) -> FakeRunner {
        let lines = self.expected_lines();
        let mut runner = FakeRunner::default();
        for (index, line) in lines.iter().enumerate() {
            if index == 3 {
                runner.reply(&self.password_call_key(), 0, "");
            } else {
                runner.reply(line, 0, "");
            }
        }
        let root = self.root.path().to_owned();
        runner.when_run(
            &lines[1],
            Box::new(move || {
                fs::write(root.join("etc/passwd"), "root:x:0:0::/root:/usr/bin/bash\n").unwrap();
                fs::write(
                    root.join("etc/group"),
                    "root:x:0:root\nwheel:x:998:\ninput:x:997:\n",
                )
                .unwrap();
                fs::remove_dir_all(root.join("home/mars")).unwrap();
            }),
        );
        let root = self.root.path().to_owned();
        runner.when_run(
            &lines[2],
            Box::new(move || {
                let passwd = fs::read_to_string(root.join("etc/passwd")).unwrap();
                fs::write(root.join("etc/passwd"), format!("{passwd}{ALICE_PASSWD}")).unwrap();
                let home = root.join("home/alice");
                fs::create_dir(&home).unwrap();
                chown(&home, Some(1000), Some(1000)).unwrap();
                let skeleton = root.join("etc/skel/.zshrc");
                if skeleton.exists() {
                    fs::copy(&skeleton, home.join(".zshrc")).unwrap();
                }
            }),
        );
        runner
    }

    fn apply(
        &self,
        runner: FakeRunner,
        answers: &InstallAnswers,
        password: &str,
    ) -> (FakeRunner, Result<Applied, StepError>) {
        let context = support::context(runner, None, self.work.path());
        let answers = InstallAnswers {
            state_seed: StateSeed {
                folder: self.seed.path().to_owned(),
            },
            ..answers.clone()
        };
        let result = runtime().block_on(apply_answers(
            &context,
            &self.target(),
            &encrypted(),
            &answers,
            &Secret::new(password.to_owned()),
        ));
        (context.runner, result)
    }
}

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn applying_the_answers_replaces_the_live_user_and_writes_every_file() {
    let run = ApplyRun::new();
    let (runner, result) = run.apply(run.runner(), &answers(), "hunter2");
    let applied = result.unwrap();
    assert_eq!(runner.command_lines(), run.expected_lines());
    let secrets: Vec<_> = runner
        .calls()
        .into_iter()
        .map(|call| call.secrets)
        .collect();
    assert_eq!(secrets[3], [(ChildFd::Three, SecretKind::AccountPassword)]);
    assert!(
        secrets
            .iter()
            .enumerate()
            .all(|(index, secrets)| index == 3 || secrets.is_empty())
    );
    assert!(runner.calls().iter().all(|call| call.input.is_none()));
    assert_eq!(applied.user.uid, 1000);
    assert_eq!(run.read("/etc/hostname"), "mars-laptop\n");
    assert_eq!(run.read("/etc/locale.conf"), "LANG=de_DE.UTF-8\n");
    assert_eq!(
        run.read("/etc/locale.gen"),
        "de_DE.UTF-8 UTF-8\n#de_DE ISO-8859-1\n#en_US.UTF-8 UTF-8\n"
    );
    assert_eq!(
        run.read("/etc/vconsole.conf"),
        "KEYMAP=de-latin1\nXKBLAYOUT=de\nXKBVARIANT=nodeadkeys\n"
    );
    assert_eq!(
        run.read("/etc/X11/xorg.conf.d/00-keyboard.conf"),
        "Section \"InputClass\"\n        Identifier \"system-keyboard\"\n        MatchIsKeyboard \"on\"\n        Option \"XkbLayout\" \"de\"\n        Option \"XkbVariant\" \"nodeadkeys\"\nEndSection\n"
    );
    assert_eq!(
        fs::read_link(run.root.path().join("etc/localtime")).unwrap(),
        Path::new("../usr/share/zoneinfo/Europe/Berlin")
    );
    assert_eq!(run.read("/etc/adjtime"), "0.0 0 0.0\n0\nLOCAL\n");
    assert_eq!(run.read("/etc/fstab"), encrypted().fstab(applied.swap));
    assert_eq!(run.read("/etc/machine-id").len(), 33);
    assert!(
        !run.root
            .path()
            .join("var/lib/mars-tripwire/known.json")
            .exists()
    );
    assert!(!run.root.path().join("home/mars").exists());
    assert_eq!(
        run.read("/home/alice/.config/mars/settings.toml"),
        "[theme]\nscheme = \"nord\"\n\n[features]\noff = [\"dictation\"]\n"
    );
    assert_eq!(
        run.read("/home/alice/.local/state/mars/welcome.json"),
        "{\"stage\":\"first\"}\n"
    );
    assert_eq!(
        run.read("/home/alice/.local/state/mars/copilot-key.json"),
        "{\"version\":1,\"device\":\"at-translated-set-2-keyboard\",\"press\":[125,42,193],\"holds\":true,\"burst_ms\":3,\"default\":\"right_ctrl\"}\n"
    );
}

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn the_state_seed_becomes_the_account_s_own() {
    let run = ApplyRun::new();
    let (_, result) = run.apply(run.runner(), &answers(), "hunter2");
    result.unwrap();
    let model = "/home/alice/.local/state/mars/models/model.onnx";
    assert_eq!(run.read(model), "weights");
    let copied = fs::metadata(run.root.path().join(model.trim_start_matches('/'))).unwrap();
    assert_eq!((copied.uid(), copied.mode() & 0o7777), (1000, 0o644));
}

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn the_new_account_starts_the_desktop_at_boot_with_mars_zshrc() {
    let run = ApplyRun::new();
    let (_, result) = run.apply(run.runner(), &answers(), "hunter2");
    result.unwrap();
    assert_eq!(run.read("/home/alice/.zshrc"), "mars zshrc");
    assert_eq!(
        fs::read_link(
            run.root
                .path()
                .join("etc/systemd/system/graphical.target.wants/mars-session@alice.service")
        )
        .unwrap(),
        Path::new("/usr/lib/systemd/system/mars-session@.service")
    );
    assert_eq!(run.read("/var/lib/mars/session-at-boot"), "");
}

#[test]
#[ignore = "it places root-owned files, so it runs only as root"]
fn a_zshrc_the_skeleton_gave_the_account_is_kept() {
    let run = ApplyRun::new();
    run.put("/etc/skel/.zshrc", "skel zshrc");
    let (_, result) = run.apply(run.runner(), &answers(), "hunter2");
    result.unwrap();
    assert_eq!(run.read("/home/alice/.zshrc"), "skel zshrc");
}

#[test]
fn answers_that_would_break_out_of_a_file_are_refused_before_anything_runs() {
    let mut broken = answers();
    broken.keyboard.xkb_variant = "x\nKEYMAP=us".to_owned();
    let mut bad_zone = answers();
    bad_zone.timezone = "../../etc/shadow".to_owned();
    let mut bad_theme = answers();
    bad_theme.theme = Some(ThemeChoice {
        scheme: "nord\"\n[features]".to_owned(),
        accent: None,
    });
    for answers in [broken, bad_zone, bad_theme] {
        let run = ApplyRun::new();
        let (runner, result) = run.apply(FakeRunner::default(), &answers, "hunter2");
        assert!(matches!(result.unwrap_err().code, ErrorCode::AnswerRefused));
        assert!(runner.calls().is_empty());
        assert_eq!(run.read("/etc/passwd"), IMAGE_PASSWD);
    }
}

#[test]
fn a_password_that_would_add_a_second_chpasswd_line_is_refused() {
    let run = ApplyRun::new();
    let (runner, result) = run.apply(FakeRunner::default(), &answers(), "x\nroot:x");
    assert!(matches!(result.unwrap_err().code, ErrorCode::AnswerRefused));
    assert!(runner.calls().is_empty());
}

#[test]
fn a_time_zone_the_image_lacks_is_refused() {
    let run = ApplyRun::new();
    let mut answers = answers();
    answers.timezone = "Mars/Olympus_Mons".to_owned();
    let (runner, result) = run.apply(FakeRunner::default(), &answers, "hunter2");
    assert!(matches!(result.unwrap_err().code, ErrorCode::AnswerRefused));
    assert!(runner.calls().is_empty());
    assert!(!Path::new(&run.target().host_path("/etc/hostname")).exists());
}
