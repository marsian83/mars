use super::folders::{Parents, drive_trash, private_dir};
use super::recording::{info_text, trash_name};
use super::*;
use crate::util::mount_table::mount_of;

const TABLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
40 22 259:3 / /home rw,relatime shared:2 - ext4 /dev/nvme0n1p3 rw
41 22 8:1 / /run/media/me/My\\040Stick rw,nosuid - vfat /dev/sda1 rw
42 22 8:2 / /run/media/me/CD ro,nosuid - iso9660 /dev/sr0 ro
43 22 0:50 / /run/user/1000/gvfs rw,nosuid - fuse.gvfsd-fuse gvfsd-fuse rw
";

#[test]
fn the_longest_mount_point_holding_the_file_is_its_top() {
    let mounts = mounts(TABLE);
    let top = |path: &str| mount_of(&mounts, Path::new(path)).unwrap().top.clone();
    assert_eq!(top("/home/me/a.txt"), PathBuf::from("/home"));
    assert_eq!(
        top("/run/media/me/My Stick/a"),
        PathBuf::from("/run/media/me/My Stick")
    );
    assert_eq!(top("/run/media/me/My"), PathBuf::from("/"));
}

#[test]
fn a_mount_point_that_is_not_utf8_keeps_its_bytes_and_the_rest_of_the_table() {
    let mut table = TABLE.as_bytes().to_vec();
    table.extend_from_slice(b"44 22 8:3 / /run/media/me/caf\xe9\\040disk rw - ext4 /dev/sdb1 rw\n");
    let mounts = mounts(&table);
    assert_eq!(mounts.len(), 6);
    assert_eq!(
        mounts[5].top.as_os_str().as_bytes(),
        b"/run/media/me/caf\xe9 disk"
    );
}

#[test]
fn long_names_are_shortened_on_a_character_boundary_to_leave_room_for_the_info_suffix() {
    let name = format!("{}é.pdf", "a".repeat(244));
    let first = trash_name(OsStr::new(&name), 1);
    assert_eq!(first.len() + INFO_SUFFIX.len(), LONGEST_NAME_BYTES - 1);
    assert!(name.as_bytes().starts_with(first.as_bytes()));
    let numbered = trash_name(OsStr::new(&name), 12);
    assert!(numbered.as_bytes().ends_with(b".12"));
    assert!(numbered.len() + INFO_SUFFIX.len() <= LONGEST_NAME_BYTES);
    assert_eq!(trash_name(OsStr::new("short.txt"), 2), "short.txt.2");
    assert_eq!(
        trash_name(OsStr::from_bytes(b"caf\xe9.txt"), 2).as_bytes(),
        b"caf\xe9.txt.2"
    );
}

#[test]
fn the_info_file_keeps_the_raw_bytes_of_the_path() {
    let info = info_text(Path::new(OsStr::from_bytes(b"l\xe9n;.txt")));
    assert!(info.contains("\nPath=l%E9n%3B.txt\n"), "{info}");
}

#[test]
fn a_trash_folder_must_be_a_real_folder_of_our_own() {
    let root = std::env::temp_dir().join(format!("mars-trash-dirs-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    fs::create_dir_all(root.join("elsewhere")).unwrap();
    private_dir(&root.join("made"), Parents::MustExist).unwrap();
    std::os::unix::fs::symlink(root.join("elsewhere"), root.join("linked")).unwrap();
    assert!(private_dir(&root.join("linked"), Parents::MustExist).is_err());
    assert!(private_dir(&root.join("no/parent"), Parents::MustExist).is_err());
    fs::create_dir(root.join("top")).unwrap();
    let uid = rustix::process::getuid().as_raw();
    std::os::unix::fs::symlink(
        root.join("elsewhere"),
        root.join(format!("top/.Trash-{uid}")),
    )
    .unwrap();
    assert!(drive_trash(&root.join("top")).is_err());
    fs::remove_file(root.join(format!("top/.Trash-{uid}"))).unwrap();
    fs::create_dir(root.join("top/.Trash")).unwrap();
    assert_eq!(
        drive_trash(&root.join("top")).unwrap(),
        root.join(format!("top/.Trash-{uid}"))
    );
    fs::remove_dir_all(&root).unwrap();
}
