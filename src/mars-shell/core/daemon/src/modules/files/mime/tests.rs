
use super::*;

const GIO_SAYS: &str = include_str!("../../../../tests/fixtures/files/gio_content_types.tsv");
const GIO_SNIFFS: &[&str] = &["noext", ".bashrc", "libx.so.1"];

fn system_types() -> MimeDb {
    MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")])
}

#[test]
fn names_get_the_types_gio_gives_them() {
    let db = system_types();
    let mut differ = Vec::new();
    for (name, expected) in GIO_SAYS.lines().filter_map(|line| line.split_once('\t')) {
        if db.by_name(name) != expected && !GIO_SNIFFS.contains(&name) {
            differ.push(format!("{name}: {} (gio {expected})", db.by_name(name)));
        }
    }
    assert!(differ.is_empty(), "{differ:#?}");
}

#[test]
fn names_whose_lowercase_changes_length_keep_their_suffix() {
    let types = system_types();
    assert_eq!(types.by_name("İİ.txt"), "text/plain");
    assert_eq!(types.by_name("İstanbul.jpg"), "image/jpeg");
    assert_eq!(types.by_name("\u{212A}elvin.png"), "image/png");
}

#[test]
fn kinds_follow_the_type_and_its_parents() {
    let db = system_types();
    let kind = |name: &str| db.kind(db.by_name(name)).as_str();
    assert_eq!(kind("a.epub"), "document");
    assert_eq!(kind("a.tar.gz"), "archive");
    assert_eq!(kind("a.json"), "code");
    assert_eq!(kind("a.md"), "text");
    assert_eq!(kind("a.xlsx"), "spreadsheet");
    assert_eq!(db.kind("application/x-matroska").as_str(), "video");
    assert!(db.is_a("application/json", "text/plain"));
    assert!(db.is_a("image/png", "image/*"));
    let textual = |name: &str| db.is_textual(db.by_name(name));
    assert!(textual("a.log") && textual("a.csv") && textual("a.json") && textual("a.sh"));
    assert!(textual("a.xml") && textual("Makefile") && textual("a.rs"));
    assert!(!textual("a.svg") && !textual("a.png") && !textual("a.pdf") && !textual("a.zip"));
}

#[test]
fn globs_take_classes_and_stars() {
    assert!(glob_matches("*.so.[0-9]*", "libx.so.1"));
    assert!(!glob_matches("[!a]*", "abc"));
    assert!(glob_matches("readme*", "readme.txt"));
}
