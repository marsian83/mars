use std::env;
use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;
use crate::aur::updates::FileState;

static MADE: AtomicUsize = AtomicUsize::new(0);

struct TestRepository {
    folder: PathBuf,
}

impl TestRepository {
    fn empty() -> TestRepository {
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("mars-store-aur-{}-{made}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let repository = TestRepository { folder };
        repository.git(&["init", "--quiet", "--initial-branch=master"]);
        repository
    }

    fn installed_at_one() -> TestRepository {
        let repository = TestRepository::empty();
        repository.release("1.0", "");
        repository
    }

    fn git(&self, arguments: &[&str]) -> String {
        mars_core_testkit::git(&self.folder, arguments)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.folder.join(name), text).unwrap();
    }

    fn write_release(&self, version: &str, more: &str) {
        self.write("PKGBUILD", build_script(version, more));
        self.write(".SRCINFO", source_info(version));
    }

    fn commit(&self) {
        self.git(&["add", "--all"]);
        self.commit_added();
    }

    fn commit_added(&self) {
        self.git(&["commit", "--quiet", "--allow-empty", "--message=change"]);
    }

    fn release(&self, version: &str, more: &str) {
        self.write_release(version, more);
        self.commit();
    }

    fn compared_with(&self, base: &str, versions: &[&str]) -> Comparison {
        let origins: Vec<Origin<'_>> = versions
            .iter()
            .map(|version| Origin::Version(version))
            .collect();
        self.compared_from(base, &origins)
    }

    fn compared_from(&self, base: &str, origins: &[Origin<'_>]) -> Comparison {
        let repository = Repository::at(&self.folder);
        let commit = repository.head().unwrap();
        compared(&repository, &commit, Some(BuiltHere { base, origins })).unwrap()
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn since_one(&self) -> Comparison {
        self.compared_with("tool", &["1.0-1"])
    }
}

impl Drop for TestRepository {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).unwrap();
    }
}

fn build_script(version: &str, more: &str) -> String {
    format!(
        "pkgname=tool\npkgver={version}\npkgrel=1\nsource=(\"tool-$pkgver.tar.gz\")\n\
         sha256sums=('{:064x}')\npackage() {{\n  make install\n}}\n{more}",
        version.len()
    )
}

fn source_info(version: &str) -> String {
    format!("pkgbase = tool\n\tpkgver = {version}\n\tpkgrel = 1\n\npkgname = tool\n")
}

fn file<'a>(comparison: &'a Comparison, name: &str) -> &'a FileChange {
    comparison
        .files
        .iter()
        .find(|file| file.name == name)
        .unwrap()
}

fn assert_cant_compare(comparison: &Comparison) {
    assert_eq!(comparison.change, ScriptChange::Unknown);
    let script = file(comparison, "PKGBUILD");
    assert_eq!(script.state, FileState::Whole);
    assert_eq!(script.lines[0], "+pkgname=tool");
    assert!(!comparison.files.iter().any(|file| file.name == ".SRCINFO"));
}

#[test]
fn a_new_version_with_its_checksums_is_routine() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.1.0", "");
    let comparison = repository.since_one();
    assert_eq!(comparison.change, ScriptChange::Routine);
    assert_eq!(comparison.files.len(), 1);
    let script = file(&comparison, "PKGBUILD");
    assert_eq!(script.state, FileState::Changed);
    assert!(script.lines[0].starts_with("@@"));
    assert!(script.lines.contains(&"-pkgver=1.0".to_string()));
    assert!(script.lines.contains(&"+pkgver=1.1.0".to_string()));
}

#[test]
fn install_scripts_outrank_the_build_script_and_other_files() {
    let repository = TestRepository::installed_at_one();
    repository.write("tool.install", "post_install() {\n  id\n}\n");
    repository.write("tool.desktop", "[Desktop Entry]\n");
    repository.release("1.1", "install=tool.install\n");
    let added = repository.since_one();
    assert_eq!(added.change, ScriptChange::NewInstallScript);
    let names: Vec<&str> = added.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["PKGBUILD", "tool.install", "tool.desktop"]);
    assert_eq!(file(&added, "tool.install").state, FileState::Added);

    repository.write("tool.install", "post_install() {\n  id -u\n}\n");
    repository.release("1.2", "install=tool.install\nid\n");
    let changed = repository.compared_with("tool", &["1.1-1"]);
    assert_eq!(changed.change, ScriptChange::InstallScriptChanged);
}

#[test]
fn a_file_the_build_script_names_as_install_script_is_one() {
    let repository = TestRepository::empty();
    repository.write("setup.sh", "id\n");
    repository.release("1.0", "");
    repository.release("1.1", "  install='setup.sh'\n");
    assert_eq!(
        repository.since_one().change,
        ScriptChange::NewInstallScript
    );
}

#[test]
fn any_file_may_be_the_install_script_when_its_name_is_worked_out() {
    for (more, change) in [
        ("install=$pkgname.sh\n", ScriptChange::InstallScriptChanged),
        ("install=./tool.sh\n", ScriptChange::InstallScriptChanged),
        ("install=$pkgname.install\n", ScriptChange::FilesChanged),
        ("", ScriptChange::FilesChanged),
    ] {
        let repository = TestRepository::empty();
        repository.write("tool.sh", "id\n");
        repository.release("1.0", more);
        repository.release("1.1", more);
        assert_eq!(repository.since_one().change, ScriptChange::Routine);
        repository.write("tool.sh", "id -u\n");
        repository.release("1.2", more);
        assert_eq!(repository.since_one().change, change, "{more:?}");
    }
}

#[test]
fn a_change_behind_a_linked_install_script_changes_the_install_script() {
    let repository = TestRepository::empty();
    repository.write("tool.sh", "id\n");
    symlink("tool.sh", repository.folder.join("tool.install")).unwrap();
    repository.release("1.0", "install=tool.install\n");
    repository.write("tool.sh", "id -u\n");
    repository.release("1.1", "install=tool.install\n");
    assert_eq!(
        repository.since_one().change,
        ScriptChange::InstallScriptChanged
    );
}

#[test]
fn a_changed_build_script_or_file_is_no_routine() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.1", "id\n");
    assert_eq!(
        repository.since_one().change,
        ScriptChange::BuildScriptChanged
    );

    repository.write("fix.patch", "+\n");
    repository.release("1.2", "id\n");
    assert_eq!(
        repository.compared_with("tool", &["1.1-1"]).change,
        ScriptChange::FilesChanged
    );
}

#[test]
fn a_change_of_mode_type_or_submodule_is_no_routine() {
    let repository = TestRepository::empty();
    repository.write("run", "id\n");
    repository.release("1.0", "");
    let run = repository.folder.join("run");

    fs::set_permissions(&run, Permissions::from_mode(0o755)).unwrap();
    repository.release("1.1", "");
    let executable = repository.since_one();
    assert_eq!(executable.change, ScriptChange::FilesChanged);
    assert_eq!(
        file(&executable, "run").lines,
        ["@@ was a plain file, is a program @@"]
    );

    fs::remove_file(&run).unwrap();
    symlink("/etc/passwd", &run).unwrap();
    repository.release("1.2", "");
    let link = repository.compared_with("tool", &["1.1-1"]);
    assert_eq!(link.change, ScriptChange::FilesChanged);
    assert!(
        file(&link, "run")
            .lines
            .contains(&"+/etc/passwd".to_string())
    );

    repository.write_release("1.3", "");
    repository.git(&["add", "--all"]);
    let head = repository.git(&["rev-parse", "HEAD"]);
    let submodule = format!("160000,{head},vendor");
    repository.git(&["update-index", "--add", "--cacheinfo", &submodule]);
    repository.commit_added();
    let vendored = repository.compared_with("tool", &["1.2-1"]);
    assert_eq!(vendored.change, ScriptChange::FilesChanged);
    assert!(file(&vendored, "vendor").lines[1].contains(&head));
}

#[test]
fn a_build_script_that_becomes_a_link_or_a_program_is_a_change() {
    let repository = TestRepository::installed_at_one();
    repository.write_release("1.1", "");
    fs::set_permissions(
        repository.folder.join("PKGBUILD"),
        Permissions::from_mode(0o755),
    )
    .unwrap();
    repository.commit();
    assert_eq!(
        repository.since_one().change,
        ScriptChange::BuildScriptChanged
    );
}

#[test]
fn a_change_pushed_later_under_the_installed_version_is_shown() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.0", "id\n");
    repository.release("1.1", "id\n");
    let comparison = repository.since_one();
    assert_eq!(comparison.change, ScriptChange::BuildScriptChanged);
    assert!(
        file(&comparison, "PKGBUILD")
            .lines
            .contains(&"+id".to_string())
    );
}

#[test]
fn a_change_an_older_commit_of_the_version_already_had_is_shown() {
    let repository = TestRepository::empty();
    repository.release("1.0", "id\n");
    repository.release("1.0", "");
    repository.release("1.1", "id\n");
    assert_eq!(
        repository.since_one().change,
        ScriptChange::BuildScriptChanged
    );
}

#[test]
fn a_version_only_the_build_script_told_still_counts_as_installed() {
    let repository = TestRepository::empty();
    repository.write("PKGBUILD", build_script("1.0", ""));
    repository.write(".SRCINFO", source_info("0.9"));
    repository.commit();
    repository.release("1.0", "id\n");
    repository.release("1.1", "id\n");
    assert_eq!(
        repository.since_one().change,
        ScriptChange::BuildScriptChanged
    );
}

#[test]
fn an_unrelated_history_merged_in_hides_nothing() {
    let repository = TestRepository::installed_at_one();
    repository.git(&["checkout", "--quiet", "--orphan", "other"]);
    repository.release("1.0", "id\n");
    repository.release("1.1", "id\n");
    repository.git(&[
        "merge",
        "--quiet",
        "--allow-unrelated-histories",
        "--strategy=ours",
        "--message=merge",
        "master",
    ]);
    assert_eq!(
        repository.since_one().change,
        ScriptChange::BuildScriptChanged
    );
}

#[test]
fn a_version_no_commit_has_cannot_be_compared() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.1", "");
    assert_cant_compare(&repository.compared_with("tool", &["0.9-1"]));
    assert_cant_compare(&repository.compared_with("tool", &["1.0-1", "0.9-1"]));
}

#[test]
fn the_recorded_commit_is_compared_although_others_claim_its_version() {
    let repository = TestRepository::empty();
    repository.release("1.0", "id\n");
    repository.release("1.0", "");
    let built = repository.head();
    repository.release("1.1", "");
    let changed = repository.since_one();
    assert_eq!(changed.change, ScriptChange::BuildScriptChanged);
    let recorded = repository.compared_from("tool", &[Origin::Commit(&built)]);
    assert_eq!(recorded.change, ScriptChange::Routine);

    repository.release("1.2", "id\n");
    let changed = repository.compared_from("tool", &[Origin::Commit(&built)]);
    assert_eq!(changed.change, ScriptChange::BuildScriptChanged);
}

#[test]
fn a_recorded_commit_the_history_lacks_cannot_be_compared() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.1", "");
    let gone = "1".repeat(40);
    assert_cant_compare(&repository.compared_from("tool", &[Origin::Commit(&gone)]));
    assert_cant_compare(
        &repository.compared_from("tool", &[Origin::Commit(&gone), Origin::Version("1.0-1")]),
    );
}

#[test]
fn a_recorded_commit_stands_in_for_a_version_no_commit_can_give() {
    let repository = TestRepository::empty();
    repository.release("1.0", "pkgver() {\n  echo 1\n}\n");
    let built = repository.head();
    repository.release("1.1", "pkgver() {\n  echo 1\n}\n");
    let origins = [Origin::Commit(built.as_str())];
    assert_eq!(
        repository.compared_from("tool-git", &origins).change,
        ScriptChange::Routine
    );
}

#[test]
fn a_new_package_is_shown_whole_and_says_when_it_has_an_install_script() {
    let repository = TestRepository::installed_at_one();
    let new = || {
        let opened = Repository::at(&repository.folder);
        of_new_package(&opened, &opened.head().unwrap()).unwrap()
    };
    let plain = new();
    assert_eq!(plain.change, ScriptChange::NewPackage);
    assert_eq!(file(&plain, "PKGBUILD").state, FileState::Whole);
    repository.release("1.0", "install=$pkgname.sh\n");
    assert_eq!(new().change, ScriptChange::NewInstallScript);
}

#[test]
fn a_package_not_built_here_cannot_be_compared() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.1", "");
    let opened = Repository::at(&repository.folder);
    let commit = opened.head().unwrap();
    assert_cant_compare(&compared(&opened, &commit, None).unwrap());
}

#[test]
fn a_history_cut_short_cannot_be_compared() {
    let repository = TestRepository::installed_at_one();
    repository.release("1.0", "id\n");
    repository.release("1.1", "id\n");
    let cut = TestRepository::empty();
    let source = format!("file://{}", repository.folder.display());
    cut.git(&["fetch", "--quiet", "--depth=2", &source, "master"]);
    cut.git(&["reset", "--quiet", "--hard", "FETCH_HEAD"]);
    assert_cant_compare(&cut.since_one());
}

#[test]
fn a_package_that_works_out_its_version_cannot_be_compared() {
    let repository = TestRepository::empty();
    repository.release("1.0", "pkgver() {\n  echo 1\n}\n");
    repository.release("1.1", "pkgver() {\n  echo 1\n}\n");
    assert_cant_compare(&repository.since_one());

    let development = TestRepository::installed_at_one();
    development.release("1.1", "");
    assert_cant_compare(&development.compared_with("tool-git", &["1.0-1"]));
}

#[test]
fn a_source_info_that_tells_another_version_than_the_build_script_is_no_routine() {
    let repository = TestRepository::installed_at_one();
    repository.write("PKGBUILD", build_script("0.5", ""));
    repository.write(".SRCINFO", source_info("1.1"));
    repository.commit();
    assert_cant_compare(&repository.since_one());
}

#[test]
fn attributes_neither_hide_a_diff_nor_pass_as_routine() {
    let repository = TestRepository::empty();
    repository.write(".gitattributes", "* -diff -text\n");
    repository.release("1.0", "");
    repository.release("1.1", "id\n");
    let changed = repository.since_one();
    assert_eq!(changed.change, ScriptChange::BuildScriptChanged);
    assert!(
        file(&changed, "PKGBUILD")
            .lines
            .contains(&"+id".to_string())
    );
    repository.release("1.2", "id\n");
    assert_cant_compare(&repository.compared_with("tool", &["1.1-1"]));
}

#[test]
fn a_source_info_link_is_never_followed() {
    let repository = TestRepository::installed_at_one();
    repository.write("PKGBUILD", build_script("1.1", ""));
    let source_info = repository.folder.join(".SRCINFO");
    fs::remove_file(&source_info).unwrap();
    symlink(Path::new("PKGBUILD"), &source_info).unwrap();
    repository.commit();
    assert_eq!(repository.since_one().change, ScriptChange::FilesChanged);
    let opened = Repository::at(&repository.folder);
    let commit = opened.head().unwrap();
    assert_eq!(opened.source_info(&commit).unwrap(), "PKGBUILD");
}

#[test]
fn hidden_bytes_are_written_out_and_long_files_say_what_is_cut() {
    let repository = TestRepository::installed_at_one();
    repository.write("tool.install", "echo\0 \x1b[2Kid\n");
    repository.write("icon.png", b"\x89PNG\0\n");
    repository.write("long.txt", "line\n".repeat(1000));
    repository.release("1.1", "");
    let comparison = repository.since_one();
    assert_eq!(
        file(&comparison, "tool.install").lines,
        ["+echo\\u{0} \\u{1b}[2Kid"]
    );
    assert_eq!(
        file(&comparison, "icon.png").lines,
        ["+(not text, 6 bytes)"]
    );
    let long = file(&comparison, "long.txt");
    assert_eq!(long.lines.len() + long.cut, 1000);
    assert!(long.cut > 0);
}

#[test]
fn a_file_too_large_to_show_says_so() {
    let repository = TestRepository::installed_at_one();
    repository.write("large.txt", "x".repeat(300 * 1024));
    repository.release("1.1", "");
    let comparison = repository.since_one();
    assert_eq!(comparison.change, ScriptChange::FilesChanged);
    assert_eq!(
        file(&comparison, "large.txt").lines,
        ["+(too large to show, 307200 bytes)"]
    );
}
