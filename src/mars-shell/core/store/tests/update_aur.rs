#![expect(clippy::unwrap_used, reason = "a test stops at the first failed step")]

use std::env;
use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use serde_json::Value;
use serde_json::json;

const BUILT_AT: u64 = 1_794_117_000;
const BEFORE_IT: u64 = 1_700_000_000;
const AFTER_IT: u64 = 1_796_000_000;
const PACMAN: &str = r#"#!/bin/sh
case " $* " in
*" -T "*libtide*) echo libtide; exit 127 ;;
*" -T "*) exit 0 ;;
*) echo "error: not expected: $*" >&2; exit 1 ;;
esac
"#;
const CURL: &str = r#"#!/bin/sh
cat "$FIXTURES/info.json" && printf 200
"#;
const GIT: &str = r#"#!/bin/sh
for argument; do
    shift
    case "$argument" in
    https://aur.archlinux.org/*) argument="file://$FIXTURES/${argument#https://aur.archlinux.org/}" ;;
    esac
    set -- "$@" "$argument"
done
PATH="$REAL_PATH"
exec git -c protocol.file.allow=always "$@"
"#;

struct Machine {
    folder: PathBuf,
    records: Vec<Value>,
}

impl Machine {
    fn made(test: &str) -> Machine {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("update-aur-{test}"));
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        let (bin, sync) = (
            folder.join("bin"),
            folder.join("pacman").join(mars_pacman::SYNC_FOLDER),
        );
        for made in [&bin, &sync, &folder.join("cache")] {
            fs::create_dir_all(made).unwrap();
        }
        let repos = mars_pacman::configured_repos().unwrap();
        let list = mars_pacman::fixtures::desc_tar(&[]);
        fs::write(mars_pacman::db_file(&sync, &repos[0]), list).unwrap();
        for (name, script) in [("pacman", PACMAN), ("curl", CURL), ("git", GIT)] {
            let program = bin.join(name);
            let script = script
                .replace("$FIXTURES", &folder.display().to_string())
                .replace("$REAL_PATH", &env::var("PATH").unwrap());
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
        }
        Machine {
            folder,
            records: Vec::new(),
        }
    }

    fn installed(&self, name: &str) {
        let entry = self
            .folder
            .join("pacman/local")
            .join(format!("{name}-1.0-1"));
        fs::create_dir_all(&entry).unwrap();
        let desc = format!(
            "%NAME%\n{name}\n\n%VERSION%\n1.0-1\n\n%BASE%\n{name}\n\n%BUILDDATE%\n{BUILT_AT}\n\n"
        );
        fs::write(entry.join("desc"), desc).unwrap();
    }

    fn submitted(
        &mut self,
        name: &str,
        first_submitted: u64,
        commits: &[AurCommit<'_>],
    ) -> Vec<String> {
        let repository = self.folder.join(format!("{name}.git"));
        fs::create_dir_all(&repository).unwrap();
        git(&repository, &["init", "--quiet"]);
        self.records.push(json!({
            "Name": name, "PackageBase": name, "Maintainer": "alice",
            "Version": format!("{}-1", commits.last().unwrap().version),
            "FirstSubmitted": first_submitted,
        }));
        commits
            .iter()
            .map(|commit| commit.pushed(&repository, name))
            .collect()
    }

    fn listed(&self) -> String {
        let info = json!({"type": "multiinfo", "results": self.records});
        fs::write(self.folder.join("info.json"), info.to_string()).unwrap();
        let path = format!(
            "{}:{}",
            self.folder.join("bin").display(),
            env::var("PATH").unwrap()
        );
        let output = Command::new(env!("CARGO_BIN_EXE_mars-store"))
            .arg("update-aur")
            .env("PATH", path)
            .env("XDG_CACHE_HOME", self.folder.join("cache"))
            .env("XDG_STATE_HOME", self.folder.join("cache"))
            .env("MARS_STORE_PACMAN_DB", self.folder.join("pacman"))
            .env("MARS_STORE_HELD", self.folder.join("held"))
            .env("MARS_STORE_REMOVED", self.folder.join("removed"))
            .env("MARS_STORE_BUILT", self.folder.join("built"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{said}");
        String::from_utf8(output.stdout).unwrap()
    }
}

#[derive(Clone, Copy)]
struct AurCommit<'a> {
    version: &'a str,
    script: &'a str,
    depends: &'a str,
}

fn plain(version: &str) -> AurCommit<'_> {
    AurCommit {
        version,
        script: "",
        depends: "",
    }
}

impl AurCommit<'_> {
    fn pushed(&self, repository: &Path, name: &str) -> String {
        let AurCommit {
            version,
            script,
            depends,
        } = self;
        fs::write(
            repository.join("PKGBUILD"),
            format!("pkgname={name}\npkgver={version}\npkgrel=1\n{script}"),
        )
        .unwrap();
        fs::write(
            repository.join(".SRCINFO"),
            format!(
                "pkgbase = {name}\n\tpkgver = {version}\n\tpkgrel = 1\n{depends}\npkgname = {name}\n"
            ),
        )
        .unwrap();
        git(repository, &["add", "--all"]);
        git(
            repository,
            &["commit", "--quiet", "--allow-empty", "--message", version],
        );
        git(repository, &["rev-parse", "HEAD"])
    }
}

fn git(folder: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .current_dir(folder)
        .args([
            "-c",
            "user.name=Alice",
            "-c",
            "user.email=alice@example.org",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(done.status.success());
    String::from_utf8(done.stdout).unwrap().trim().to_string()
}

fn line_of<'listed>(listed: &'listed str, name: &str) -> &'listed str {
    listed
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("{name} isn't in {listed}"))
}

#[test]
fn a_package_built_earlier_is_routine_only_when_its_name_was_in_the_aur_by_then() {
    let mut machine = Machine::made("earlier");
    for name in ["notekeep", "takenover"] {
        machine.installed(name);
    }
    machine.submitted("notekeep", BEFORE_IT, &[plain("1.0"), plain("1.1")]);
    let hostile = |version| AurCommit {
        script: "id\n",
        ..plain(version)
    };
    machine.submitted("takenover", AFTER_IT, &[hostile("1.0"), hostile("1.1")]);
    let listed = machine.listed();
    assert!(!line_of(&listed, "notekeep").contains('!'), "{listed}");
    assert!(
        line_of(&listed, "takenover").ends_with("! can't be compared with your version"),
        "{listed}"
    );
}

#[test]
fn the_commit_the_helper_recorded_is_what_an_update_is_compared_with() {
    let mut machine = Machine::made("recorded");
    for name in ["recorded", "stale"] {
        machine.installed(name);
    }
    let other = AurCommit {
        script: "id\n",
        ..plain("1.0")
    };
    let commits = [other, plain("1.0"), plain("1.1")];
    let recorded = machine.submitted("recorded", AFTER_IT, &commits);
    let stale = machine.submitted("stale", AFTER_IT, &commits);
    fs::write(
        machine.folder.join("built"),
        format!(
            "recorded 1.0-1 {BUILT_AT} recorded {}\nstale 1.0-1 {BEFORE_IT} stale {}\n",
            recorded[1], stale[1]
        ),
    )
    .unwrap();
    let listed = machine.listed();
    assert!(!line_of(&listed, "recorded").contains('!'), "{listed}");
    assert!(
        line_of(&listed, "stale").contains("can't be compared"),
        "{listed}"
    );
}

#[test]
fn a_new_package_an_update_brings_in_marks_it() {
    let mut machine = Machine::made("brought-in");
    machine.installed("tidechart");
    let needing = AurCommit {
        depends: "\tdepends = libtide\n",
        ..plain("1.1")
    };
    machine.submitted("tidechart", BEFORE_IT, &[plain("1.0"), needing]);
    let library = AurCommit {
        script: "install=$pkgname.install\n",
        ..plain("3.0")
    };
    machine.submitted("libtide", BEFORE_IT, &[library]);
    let listed = machine.listed();
    assert!(
        line_of(&listed, "tidechart")
            .ends_with("! new install script, runs as root · also builds libtide"),
        "{listed}"
    );
}
