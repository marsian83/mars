
use super::*;

fn named(name: &str, number: u32) -> String {
    numbered(OsStr::new(name), number)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn numbers_go_before_the_extension_and_tar_suffixes_stay_whole() {
    assert_eq!(named("photo.jpg", 2), "photo 2.jpg");
    assert_eq!(named("backup.tar.gz", 2), "backup 2.tar.gz");
    assert_eq!(named("Notes", 3), "Notes 3");
    assert_eq!(named(".bashrc", 2), ".bashrc 2");
    assert_eq!(named("a.b.c", 2), "a.b 2.c");
}

#[test]
fn temp_names_are_hidden_marked_and_fit_a_name() {
    let placer = Placer::new(JobId(7), MountKind::Local);
    assert_eq!(placer.temp_name(OsStr::new("a.txt")), ".a.txt.mars-part-7");
    let long = "x".repeat(255);
    assert_eq!(placer.temp_name(OsStr::new(&long)).len(), 255);
}

#[test]
fn long_names_are_cut_between_characters() {
    let placer = Placer::new(JobId(7), MountKind::Local);
    let wide = "日".repeat(85);

    let temp = placer.temp_name(OsStr::new(&wide));

    assert!(temp.len() <= LONGEST_NAME_BYTES);
    assert!(temp.to_str().is_some(), "{temp:?}");
}

#[test]
fn numbered_long_names_still_fit_a_name() {
    let wide = named(&"日".repeat(85), 2);
    assert!(wide.len() <= LONGEST_NAME_BYTES);
    assert!(wide.ends_with(" 2"), "{wide}");
    assert!(!wide.contains('\u{FFFD}'), "{wide}");

    let latin = named(&format!("{}.txt", "x".repeat(251)), 2);
    assert_eq!(latin.len(), LONGEST_NAME_BYTES);
    assert!(latin.ends_with("x 2.txt"), "{latin}");

    let all_extension = named(&format!("a.{}", "x".repeat(253)), 12);
    assert_eq!(all_extension.len(), LONGEST_NAME_BYTES);
    assert!(all_extension.ends_with(" 12"), "{all_extension}");
}
