use std::fs;
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde_json::Value;
use serde_json::json;
use sha1::Digest;
use sha1::Sha1;

use super::ANSWER_WITHIN;
use super::Fixture;

const PACKAGE: &str = "firefox-esr-bin";
const PINNED: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";
const DIFFERENT: &str = "3333333333333333333333333333333333333333";
const METADATA: &str = "4444444444444444444444444444444444444444";
const SCRIPT: &str = "5555555555555555555555555555555555555555";
const PACMAN: &str = r#"#!/bin/sh
[ "$3" = -T ] && [ "$5" = firefox-unreviewed ] || exit 1
echo firefox-unreviewed
exit 127
"#;

fn reviewed_commit(root: &Path, tree: &str) {
    let body = format!("tree {tree}\n\nReviewed copy\n");
    let object = format!("commit {}\0{body}", body.len());
    let head = mars_fetch::http::hex(&Sha1::digest(object.as_bytes()));
    assert_ne!(head, PINNED);
    fs::write(root.join("refs"), format!("{head}\trefs/heads/master\n200")).unwrap();
    let (prefix, rest) = head.split_at(2);
    let folder = root.join("objects").join(prefix);
    fs::create_dir_all(&folder).unwrap();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(object.as_bytes()).unwrap();
    let mut response = encoder.finish().unwrap();
    response.extend_from_slice(b"200");
    fs::write(folder.join(rest), response).unwrap();
}

fn cached_package(root: &Path, package: &str, dependencies: &str) {
    let folder = root.join("mars/store/aur").join(package);
    let git = folder.join(".git");
    fs::create_dir_all(&git).unwrap();
    let source = format!(
        "pkgbase = {package}\npkgver = 1.0\npkgrel = 1\npkgname = {package}\n{dependencies}"
    );
    let entry = format!("100644 blob {METADATA} {:>7}\t.SRCINFO\0", source.len());
    fs::write(git.join("metadata"), entry).unwrap();
    fs::write(git.join(METADATA), source).unwrap();
    fs::write(folder.join(".SRCINFO"), "pkgver = 9.0\npkgrel = 1\n").unwrap();
}

fn fixture(name: &str, reviewed_tree: &str) -> Fixture {
    let fixture = Fixture::new(name);
    let root = &fixture.root;
    let git = format!(
        r#"#!/bin/sh
[ "$GIT_NO_REPLACE_OBJECTS" = 1 ] || exit 1
while [ "$1" = -c ]; do shift 2; done
[ "$1" = --git-dir ] || exit 1
folder=${{2%/.git}}
shift 2
case "$*" in
    "rev-parse --verify HEAD") echo {PINNED} ;;
    "rev-parse --verify {PINNED}^{{tree}}") case "$folder" in */mars/store/aur/{PACKAGE}) echo {TREE} ;; esac ;;
    "ls-tree -z -l {PINNED} -- .SRCINFO") exec /usr/bin/cat "$folder/.git/metadata" ;;
    "ls-tree -z -l {PINNED} --") exec /usr/bin/cat "$folder/.git/metadata" "$folder/.git/files" ;;
    "cat-file blob "*) exec /usr/bin/cat "$folder/.git/$3" ;;
    *) exit 1 ;;
esac
"#
    );
    super::program(root, "git", &git);
    super::program(root, "pacman-conf", "#!/bin/sh\nexit 0\n");
    super::program(root, "pacman", PACMAN);
    cached_package(root, PACKAGE, "");
    reviewed_commit(root, reviewed_tree);
    fixture
}

fn reply(fixture: &Fixture, op: &str, args: &Value) -> Value {
    let mut store = fixture.store();
    store.pushed("store.installed", |_| true);
    store.call(2, op, args);
    let answer = loop {
        let line = store.lines.recv_timeout(ANSWER_WITHIN).unwrap();
        if line["id"] == 2 {
            break line;
        }
    };
    store.finished();
    answer
}

fn install(fixture: &Fixture) -> Value {
    let args = json!({"kind": "install", "id": format!("pkg:{PACKAGE}"), "vaur": true});
    let answer = reply(fixture, "plan", &args);
    assert_eq!(
        fs::read_link(fixture.root.join("mars/store/local")).unwrap(),
        fixture.root.join("pacman/local")
    );
    answer
}

#[test]
fn script_shows_pinned_regular_files_even_when_the_checkout_was_edited() {
    let fixture = fixture("dirty", TREE);
    let folder = fixture.root.join("mars/store/aur").join(PACKAGE);
    fs::write(folder.join("PKGBUILD"), "edited").unwrap();
    fs::write(folder.join("local.install"), "untracked").unwrap();
    let files = format!(
        "100755 blob {SCRIPT}       6\tPKGBUILD\0\
         120000 blob {SCRIPT}       6\tlink\0\
         100644 blob {DIFFERENT}  262145\tbig\0"
    );
    fs::write(folder.join(".git/files"), files).unwrap();
    fs::write(folder.join(".git").join(SCRIPT), "pinned").unwrap();
    let answer = reply(&fixture, "script", &json!({"package": PACKAGE}));
    let result = &answer["done"];
    assert_eq!(result["commit"], PINNED, "{answer}");
    let files = result["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0], json!({"name": "PKGBUILD", "text": "pinned"}));
    assert_eq!(files[1]["name"], ".SRCINFO");
    assert!(files[1]["text"].as_str().unwrap().contains("pkgver = 1.0"));
}

#[test]
fn a_symlink_in_place_of_the_pinned_metadata_blocks_planning() {
    let fixture = fixture("symlink", TREE);
    let folder = fixture.root.join("mars/store/aur").join(PACKAGE);
    let metadata = folder.join(".git/metadata");
    let mut entry = fs::read(&metadata).unwrap();
    entry[..6].copy_from_slice(b"120000");
    fs::write(metadata, entry).unwrap();
    let answer = install(&fixture);
    assert_eq!(answer["failed"]["code"], "failed", "{answer}");
    assert!(
        answer["failed"]["msg"]
            .as_str()
            .unwrap()
            .contains(".SRCINFO")
    );
}

#[test]
fn matching_files_keep_the_pinned_aur_commit_in_both_lists() {
    let fixture = fixture("plan", TREE);
    let answer = install(&fixture);
    let plan = &answer["done"]["plan"];
    assert!(plan["id"].is_string(), "{answer}");
    for key in ["aur", "first_aur"] {
        assert_eq!(plan[key].as_array().unwrap().len(), 1);
        assert_eq!(plan[key][0]["package"], PACKAGE);
        assert_eq!(plan[key][0]["commit"], PINNED);
        assert_eq!(plan[key][0]["vaur_match"], true);
    }
}

#[test]
fn matching_versions_with_different_files_do_not_produce_an_install_plan() {
    let fixture = fixture("changed-tree", DIFFERENT);
    let answer = install(&fixture);
    assert_eq!(answer["failed"]["code"], "vaur_mismatch", "{answer}");
    assert!(answer.get("done").is_none());
}

#[test]
fn one_unreviewed_aur_dependency_blocks_the_whole_plan() {
    let fixture = fixture("dependency", TREE);
    cached_package(&fixture.root, PACKAGE, "depends = firefox-unreviewed\n");
    cached_package(&fixture.root, "firefox-unreviewed", "");
    let answer = install(&fixture);
    assert_eq!(answer["failed"]["code"], "vaur_mismatch", "{answer}");
    assert!(
        answer["failed"]["msg"]
            .as_str()
            .unwrap()
            .contains("firefox-unreviewed")
    );
    assert!(answer.get("done").is_none());
}
