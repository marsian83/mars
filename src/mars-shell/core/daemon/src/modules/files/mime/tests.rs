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
fn office_and_book_types_keep_their_kind_and_lose_the_archive_parents() {
    let db = system_types();
    let kind = |name: &str| db.kind(db.by_name(name)).as_str();
    for (name, expected) in [
        ("a.docx", "document"),
        ("a.dotx", "document"),
        ("a.odt", "document"),
        ("a.odg", "document"),
        ("a.xlsx", "spreadsheet"),
        ("a.ods", "spreadsheet"),
        ("a.pptx", "slides"),
        ("a.odp", "slides"),
        ("a.doc", "document"),
        ("a.xls", "spreadsheet"),
        ("a.ppt", "slides"),
        ("a.rtf", "document"),
        ("a.epub", "document"),
        ("a.jar", "archive"),
        ("a.zip", "archive"),
    ] {
        assert_eq!(kind(name), expected, "{name}");
    }
    let opens_as = |name: &str| {
        db.opening_lineage(db.by_name(name))
            .contains(&"application/zip")
    };
    for name in [
        "a.docx", "a.dotx", "a.odt", "a.odg", "a.xlsx", "a.pptx", "a.epub",
    ] {
        assert!(
            db.lineage(db.by_name(name)).contains(&"application/zip"),
            "{name}"
        );
        assert!(!opens_as(name), "{name}");
    }
    for name in ["a.zip", "a.jar"] {
        assert!(opens_as(name), "{name}");
    }
    let browsable = |name: &str| crate::modules::files::archive::path::is_browsable(&db, name);
    for name in [
        "a.docx", "a.dotx", "a.odt", "a.odg", "a.xlsx", "a.epub", "a.rtf",
    ] {
        assert!(!browsable(name), "{name}");
    }
    for name in ["a.zip", "a.jar", "a.tar.gz"] {
        assert!(browsable(name), "{name}");
    }
    let rich = db.by_name("a.rtf");
    assert!(db.lineage(rich).contains(&"text/plain"));
    assert!(!db.opening_lineage(rich).contains(&"text/plain"));
    assert_eq!(db.opening_lineage(rich).first(), db.lineage(rich).first());
    assert!(db.opening_lineage("text/x-python").contains(&"text/plain"));
}

#[test]
fn globs_take_classes_and_stars() {
    assert!(glob_matches("*.so.[0-9]*", "libx.so.1"));
    assert!(!glob_matches("[!a]*", "abc"));
    assert!(glob_matches("readme*", "readme.txt"));
}
