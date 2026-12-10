use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::trash::{MountTable, TrashPlace, Untrashable, mounts, trashed, usable_place};
use mars_core_testkit::DeadMount;

const TABLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
40 22 259:3 / /home rw,relatime shared:2 - ext4 /dev/nvme0n1p3 rw
41 22 8:1 / /run/media/me/My\\040Stick rw,nosuid - vfat /dev/sda1 rw
42 22 8:2 / /run/media/me/CD ro,nosuid - iso9660 /dev/sr0 ro
43 22 0:50 / /run/user/1000/gvfs rw,nosuid - fuse.gvfsd-fuse gvfsd-fuse rw
44 22 0:51 / /mnt/sshfs rw - fuse.sshfs me@host: rw
45 22 0:52 / /mnt/cloud rw - fuse.rclone drive: rw
46 22 0:53 / /mnt/nfs rw - nfs4 nas:/export rw
47 22 0:54 / /mnt/smb rw - smbfs nas:share rw
48 22 0:55 / /mnt/afs rw - afs AFS rw
49 22 0:21 / /proc rw,nosuid - proc proc rw
";

const HOME_TRASH: &str = "/home/me/.local/share/Trash";

fn table() -> MountTable {
    MountTable::new(mounts(TABLE), Path::new(HOME_TRASH))
}

fn place(path: &str) -> TrashPlace {
    table().place_for(Path::new(path))
}

fn why(path: &str) -> &'static str {
    match place(path) {
        TrashPlace::NoTrashHere { why } | TrashPlace::Refused { why } => why,
        other => panic!("{path} would go to {other:?}"),
    }
}

const NO_TRASH_HERE: &str = "no_trash_here";

fn code_of(why: &Untrashable) -> &'static str {
    match why {
        Untrashable::NoTrashHere(_) => NO_TRASH_HERE,
        Untrashable::Refused(_) | Untrashable::Failed(_) => "no_trash",
    }
}

fn refusal_code(path: &str, places: &MountTable) -> &'static str {
    code_of(&usable_place(Path::new(path), places).unwrap_err())
}

fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

#[test]
fn network_and_fuse_mounts_take_nothing_new() {
    for path in [
        "/mnt/sshfs/a.txt",
        "/mnt/cloud/a.txt",
        "/mnt/nfs/a.txt",
        "/mnt/smb/a.txt",
        "/mnt/afs/a.txt",
    ] {
        assert_eq!(why(path), "network places have no Trash here", "{path}");
    }
    assert_eq!(
        why("/run/user/1000/gvfs/smb-share:server=a,share=b/x"),
        "network places and phones have no Trash here"
    );
    assert_eq!(why("/run/media/me/CD/x"), "its drive is read-only");
    assert_eq!(why("/proc/1/x"), "its file system has no Trash");
}

#[test]
fn only_a_place_without_a_trash_says_so_every_other_refusal_stays_plain() {
    for path in [
        "/mnt/sshfs/a.txt",
        "/mnt/nfs/a.txt",
        "/run/user/1000/gvfs/smb-share:server=a,share=b/x",
        "/proc/1/x",
    ] {
        assert_eq!(refusal_code(path, &table()), NO_TRASH_HERE, "{path}");
    }
    for path in [
        "/run/media/me/CD/x".to_string(),
        format!("{HOME_TRASH}/files/a.txt"),
        HOME_TRASH.to_string(),
        "/home/me/.local".to_string(),
        "/home".to_string(),
    ] {
        assert_eq!(refusal_code(&path, &table()), "no_trash", "{path}");
    }
    let unmounted = MountTable::new(
        mounts("40 22 259:3 / /home rw - ext4 /dev/b rw\n"),
        Path::new(HOME_TRASH),
    );
    assert_eq!(why_unmounted(&unmounted), "it is on no mounted drive");
    assert_eq!(refusal_code("/srv/x", &unmounted), "no_trash");
}

fn why_unmounted(places: &MountTable) -> &'static str {
    match places.place_for(Path::new("/srv/x")) {
        TrashPlace::Refused { why } => why,
        other => panic!("/srv/x would go to {other:?}"),
    }
}

#[test]
fn local_drives_take_items_into_their_own_trash() {
    assert_eq!(place("/home/me/a.txt"), TrashPlace::Home);
    assert_eq!(
        place("/run/media/me/My Stick/x"),
        TrashPlace::Drive {
            top: PathBuf::from("/run/media/me/My Stick")
        }
    );
    assert_eq!(
        place("/srv/x"),
        TrashPlace::Drive {
            top: PathBuf::from("/")
        }
    );
}

#[test]
fn anything_inside_a_trash_is_already_in_the_trash() {
    let stick = "/run/media/me/My Stick";
    for path in [
        format!("{HOME_TRASH}/files/a.txt"),
        format!("{HOME_TRASH}/files/folder/b.txt"),
        format!("{HOME_TRASH}/info/a.txt.trashinfo"),
        format!("{HOME_TRASH}/files"),
        format!("{HOME_TRASH}/info"),
        HOME_TRASH.to_string(),
        format!("{stick}/.Trash-{}/files/a.txt", uid()),
        format!("{stick}/.Trash-{}", uid()),
        format!("{stick}/.Trash/{}/files/a.txt", uid()),
        format!("{stick}/.Trash"),
    ] {
        assert_eq!(why(&path), "it is already in the Trash", "{path}");
        assert!(usable_place(Path::new(&path), &table()).is_err(), "{path}");
    }
    assert_eq!(
        place("/home/me/.local/share/Trash notes.txt"),
        TrashPlace::Home
    );
}

#[test]
fn a_folder_reached_through_a_link_goes_to_the_trash_of_the_drive_it_is_on() {
    let root = std::env::temp_dir().join(format!("mars-trash-places-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let stick = root.join("stick");
    let home = root.join("home");
    fs::create_dir_all(&stick).unwrap();
    fs::create_dir_all(&home).unwrap();
    symlink(&stick, home.join("Stick")).unwrap();
    let table = format!(
        "22 1 259:2 / / rw - ext4 /dev/a rw\n41 22 8:1 / {} rw - vfat /dev/b rw\n",
        stick.display()
    );
    let places = MountTable::new(mounts(&table), &home.join(".local/share/Trash"));
    assert_eq!(
        places.place_for(&home.join("Stick/a.txt")),
        TrashPlace::Drive { top: stick.clone() }
    );
    assert_eq!(places.place_for(&home.join("Stick")), TrashPlace::Home);
    fs::write(stick.join("a.txt"), "a").unwrap();
    let usable = usable_place(&home.join("Stick/a.txt"), &places).unwrap();
    let trashed = trashed(&home.join("Stick/a.txt"), &usable).unwrap();
    let info = fs::read_to_string(trashed.trash.join("info/a.txt.trashinfo")).unwrap();
    assert!(info.contains("\nPath=a.txt\n"), "{info}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_home_that_is_its_own_mount_keeps_folders_named_like_a_drive_trash() {
    let table = "\
22 1 259:2 / / rw - ext4 /dev/a rw
40 22 259:3 / /home/me rw - ext4 /dev/b rw
";
    let places = MountTable::new(mounts(table), Path::new(HOME_TRASH));
    for path in [
        "/home/me/.Trash/notes.txt".to_string(),
        format!("/home/me/.Trash-{}/notes.txt", uid()),
    ] {
        assert_eq!(
            places.place_for(Path::new(&path)),
            TrashPlace::Home,
            "{path}"
        );
    }
}

#[test]
fn a_trash_folder_is_found_in_any_case_where_the_drive_ignores_case() {
    let table = "\
22 1 259:2 / / rw - ext4 /dev/a rw
40 22 259:3 / /home rw - ext4 /dev/b rw
41 22 8:1 / /run/media/me/Stick rw - vfat /dev/c rw
42 22 8:2 / /mnt/data rw - ext4 /dev/d rw
";
    let places = MountTable::new(mounts(table), Path::new(HOME_TRASH));
    for path in [
        format!("/run/media/me/Stick/.trash-{}/files/a.txt", uid()),
        "/run/media/me/Stick/.TRASH/x".to_string(),
    ] {
        assert_eq!(
            places.place_for(Path::new(&path)),
            TrashPlace::Refused {
                why: "it is already in the Trash"
            },
            "{path}"
        );
    }
    assert_eq!(
        places.place_for(Path::new(&format!("/mnt/data/.trash-{}/a.txt", uid()))),
        TrashPlace::Drive {
            top: PathBuf::from("/mnt/data")
        }
    );
}

#[test]
fn a_folder_holding_the_trash_is_refused_even_when_reached_through_a_link() {
    let root = std::env::temp_dir().join(format!("mars-trash-holds-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let share = root.join("home/.local/share");
    fs::create_dir_all(share.join("Trash/files")).unwrap();
    fs::create_dir_all(share.join("Trash/info")).unwrap();
    symlink(root.join("home/.local"), root.join("home/local-link")).unwrap();
    let places = MountTable::new(
        mounts("22 1 259:2 / / rw - ext4 /dev/a rw\n"),
        &share.join("Trash"),
    );
    let error = usable_place(&root.join("home/local-link/share"), &places).unwrap_err();
    assert_eq!(error.to_string(), "the Trash is inside it");
    assert_eq!(code_of(&error), "no_trash");
    assert!(share.is_dir());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_path_is_never_resolved_past_the_top_of_a_mount_that_may_stall() {
    let root = std::env::temp_dir().join(format!("mars-trash-untouched-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    fs::create_dir_all(root.join("share")).unwrap();
    symlink(root.join("elsewhere"), root.join("share/link")).unwrap();
    let table = format!(
        "22 1 259:2 / / rw - ext4 /dev/a rw\n40 22 0:50 / {} rw - fuse.sshfs x rw\n",
        root.join("share").display()
    );
    let places = MountTable::new(mounts(&table), Path::new(HOME_TRASH));
    assert_eq!(
        places.real_folder(&root.join("share/link/a")),
        root.join("share/link/a")
    );
    let local = MountTable::new(
        mounts("22 1 259:2 / / rw - ext4 /dev/a rw\n"),
        Path::new(HOME_TRASH),
    );
    assert_eq!(
        local.real_folder(&root.join("share/link/a")),
        root.join("elsewhere/a")
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_link_into_a_dead_mount_is_placed_without_touching_the_mount() {
    let root = std::env::temp_dir().join(format!("mars-trash-dead-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    fs::create_dir_all(&root).unwrap();
    let Ok(mount) = DeadMount::new(&root.join("mount")) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    symlink(&mount.path, root.join("link")).unwrap();
    let inside = root.join("link/folder/a.txt");
    let (answer, answered) = mpsc::channel();
    thread::spawn(move || {
        let places = MountTable::read();
        let real = places.real_folder(&inside);
        let code = usable_place(&inside, &places)
            .map(|_| ())
            .map_err(|why| code_of(&why));
        answer.send((real, code)).ok();
    });
    let (real, code) = answered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(real, mount.path.join("folder/a.txt"));
    assert_eq!(code, Err(NO_TRASH_HERE));
    assert_eq!(mount.stuck_threads(), 0);
    drop(mount);
    fs::remove_dir_all(&root).unwrap();
}

fn drive_at(top: &Path, options: &str) -> MountTable {
    let line = format!(
        "60 22 0:60 / {} {options} - ext4 /dev/sdz1 {options}\n",
        top.display()
    );
    MountTable::new(mounts(format!("{TABLE}{line}")), Path::new(HOME_TRASH))
}

#[test]
fn a_drive_whose_trash_the_user_may_not_make_has_no_trash_here_but_a_read_only_one_refuses() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let top = std::env::temp_dir().join(format!("mars-trash-unmade-{}", std::process::id()));
    fs::create_dir_all(top.join("mine")).unwrap();
    let file = top.join("mine/report.txt");
    fs::write(&file, "draft").unwrap();
    fs::set_permissions(&top, fs::Permissions::from_mode(0o555)).unwrap();
    let file = file.to_str().unwrap();

    let writable = refusal_code(file, &drive_at(&top, "rw"));
    let read_only = refusal_code(file, &drive_at(&top, "ro"));

    fs::set_permissions(&top, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&top).ok();
    assert_eq!(writable, NO_TRASH_HERE);
    assert_eq!(read_only, "no_trash");
}

#[test]
fn a_trash_of_ones_own_that_cant_take_its_folders_is_a_plain_failure() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let top = std::env::temp_dir().join(format!("mars-trash-broken-{}", std::process::id()));
    let own = top.join(format!(".Trash-{}", uid()));
    fs::create_dir_all(&own).unwrap();
    fs::write(top.join("report.txt"), "draft").unwrap();
    fs::set_permissions(&own, fs::Permissions::from_mode(0o555)).unwrap();
    let file = top.join("report.txt");

    let code = refusal_code(file.to_str().unwrap(), &drive_at(&top, "rw"));

    fs::set_permissions(&own, fs::Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir_all(&top).ok();
    assert_eq!(code, "no_trash");
}

#[test]
fn a_copy_lists_what_it_adds_only_where_no_trash_can_be_had() {
    let root = std::env::temp_dir().join(format!("mars-no-trash-inside-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let stick = root.join("stick");
    let home = root.join("home");
    fs::create_dir_all(stick.join("Photos")).unwrap();
    fs::create_dir_all(&home).unwrap();
    symlink(&stick, home.join("Stick")).unwrap();
    let stick_table = format!(
        "22 1 259:2 / / rw - ext4 /dev/a rw\n41 22 8:1 / {} rw - vfat /dev/b rw\n",
        stick.display()
    );
    let places = MountTable::new(mounts(&stick_table), &home.join(".local/share/Trash"));
    assert!(!places.takes_no_trash_inside(&stick.join("Photos")));

    fs::set_permissions(&stick, fs::Permissions::from_mode(0o555)).unwrap();
    let locked_stick = places.takes_no_trash_inside(&stick.join("Photos"));
    let through_a_link = places.takes_no_trash_inside(&home.join("Stick"));
    fs::set_permissions(&stick, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(locked_stick);
    assert!(through_a_link);

    assert!(table().takes_no_trash_inside(Path::new("/mnt/sshfs/films")));
    assert!(!table().takes_no_trash_inside(Path::new("/run/media/me/CD/songs")));
    assert!(!table().takes_no_trash_inside(Path::new("/home/me/Documents")));
}

#[test]
fn a_drive_whose_shared_trash_cant_take_ones_own_folder_takes_no_trash() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let root =
        std::env::temp_dir().join(format!("mars-shared-trash-unmade-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let stick = root.join("stick");
    let shared = stick.join(".Trash");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(stick.join("Photos")).unwrap();
    let stick_table = format!("41 22 8:1 / {} rw - vfat /dev/b rw\n", stick.display());
    let places = MountTable::new(mounts(&stick_table), &root.join("home/.local/share/Trash"));
    let set_mode = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };

    set_mode(&shared, 0o1555);
    set_mode(&stick, 0o555);
    let shared_locked = places.takes_no_trash_inside(&stick.join("Photos"));
    set_mode(&shared, 0o1777);
    let shared_open = places.takes_no_trash_inside(&stick.join("Photos"));
    set_mode(&stick, 0o755);
    fs::remove_dir_all(&root).unwrap();

    assert!(shared_locked);
    assert!(!shared_open);
}
