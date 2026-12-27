#![expect(clippy::unwrap_used, reason = "a test stops at the first failed step")]

use std::env;
use std::fs;
use std::fs::Permissions;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::ChildStdin;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;
use std::time::SystemTime;

use mars_store_catalog::App;
use mars_store_catalog::AppEntry;
use mars_store_catalog::Categories;
use mars_store_catalog::Contents;
use mars_store_catalog::Details;
use mars_store_catalog::Kind;
use mars_store_catalog::Link;
use mars_store_catalog::Popularity;
use mars_store_catalog::Source;
use mars_store_catalog::Today;
use serde_json::Value;
use serde_json::json;

const ANSWER_WITHIN: Duration = Duration::from_secs(30);
const INSTALLED: &[(&str, &str)] = &[
    (
        "firefox-145.0-1",
        "%NAME%\nfirefox\n\n%VERSION%\n145.0-1\n\n",
    ),
    (
        "tidechart-0.9.2-1",
        "%NAME%\ntidechart\n\n%VERSION%\n0.9.2-1\n\n%BUILDDATE%\n1794117000\n\n%BASE%\ntidechart\n\n",
    ),
    (
        "notekeep-bin-2.4.0-1",
        "%NAME%\nnotekeep-bin\n\n%VERSION%\n2.4.0-1\n\n%BUILDDATE%\n1794117000\n\n%BASE%\nnotekeep-bin\n\n",
    ),
];
const OFFERED: &[(&str, &str)] = &[
    (
        "firefox-146.0-1",
        "%NAME%\nfirefox\n\n%VERSION%\n146.0-1\n\n%CSIZE%\n80000000\n\n",
    ),
    (
        "cmake-4.0-1",
        "%NAME%\ncmake\n\n%VERSION%\n4.0-1\n\n%CSIZE%\n1000000\n\n",
    ),
];
const PACMAN: &str = r#"#!/bin/sh
case " $* " in
*" -T "*"tidechart>="*) echo "tidechart>=0.9.3"; exit 127 ;;
*" -T "*cmake*) echo cmake; exit 127 ;;
*" -T "*) exit 0 ;;
*" -Sup "*cmake*) echo "firefox 146.0-1 extra 80000000"; echo "cmake 4.0-1 extra 1000000" ;;
*" -Sup "*) echo "firefox 146.0-1 extra 80000000" ;;
*) echo "error: not expected: $*" >&2; exit 1 ;;
esac
"#;
const CURL: &str = r#"#!/bin/sh
for url; do :; done
while [ $# -gt 0 ]; do
    [ "$1" = -o ] && into=$2
    shift
done
case "$url" in
*.db) cp "$FIXTURES/list.db" "$into" && printf 200 ;;
https://vaur.butterfly.so/rpc/v5/info*)
    echo "$url" >> "$FIXTURES/vaur-asked"
    cat "$FIXTURES/vaur.json" && printf 200 ;;
https://vaur.butterfly.so/tidechart.git/info/refs)
    git -C "$FIXTURES/tidechart.git" rev-parse HEAD | sed 's/$/ refs\/heads\/master/' | tr ' ' '\t'
    printf 200 ;;
https://vaur.butterfly.so/tidechart.git/objects/*)
    cat "$FIXTURES/tidechart.git/.git/objects/${url#*/objects/}" && printf 200 ;;
*/rpc/v5/info*)
    echo asked >> "$FIXTURES/info-asked"
    while [ -e "$FIXTURES/aur-slow" ]; do sleep 0.05; done
    [ -e "$FIXTURES/aur-down" ] && exit 7
    cat "$FIXTURES/info.json" && printf 200 ;;
*) exit 7 ;;
esac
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

fn tidechart() -> AppEntry<'static> {
    AppEntry {
        app: App {
            id: "org.example.Tidechart",
            name: "Tidechart",
            summary: "Shows the tides",
            package: "tidechart",
            icon: None,
            popularity: Popularity::from_percent(1.0),
            categories: Categories::of(&["Utility"]),
            source: Source::Aur,
            link: Link::Id,
            kind: Kind::Bare,
            full_page: false,
            brand: None,
        },
        search: "tidechart",
        details: Details {
            categories: vec!["Utility"],
            ..Details::default()
        },
    }
}

fn catalog_bytes() -> Vec<u8> {
    let contents = Contents {
        built: SystemTime::now(),
        apps: vec![tidechart()],
        today: Today::default(),
        aur: Vec::new(),
        popularity: Vec::new(),
    };
    mars_store_catalog::write(&contents).unwrap()
}

fn git(folder: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(folder)
        .args([
            "-c",
            "user.name=Alice",
            "-c",
            "user.email=alice@example.org",
        ])
        .args(["-c", "commit.gpgSign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(done.success());
}

fn committed(repository: &Path, name: &str, version: &str, extra: &str) {
    fs::write(
        repository.join("PKGBUILD"),
        format!("pkgname={name}\npkgver={version}\npkgrel=1\n{extra}"),
    )
    .unwrap();
    let needs = if name.ends_with("-bin") {
        ""
    } else {
        "\tmakedepends = cmake\n"
    };
    fs::write(
        repository.join(".SRCINFO"),
        format!(
            "pkgbase = {name}\n\tpkgver = {version}\n\tpkgrel = 1\n\tarch = any\n{needs}\n\
             pkgname = {name}\n"
        ),
    )
    .unwrap();
    git(repository, &["add", "--all"]);
    git(repository, &["commit", "--quiet", "--message", version]);
}

fn aur_record(name: &str, version: &str) -> Value {
    json!({"Name": name, "PackageBase": name, "Version": version, "Maintainer": "alice",
        "FirstSubmitted": 1_700_000_000})
}

fn written_fixtures(fixtures: &Path) {
    let tidechart = fixtures.join("tidechart.git");
    let notekeep = fixtures.join("notekeep-bin.git");
    for repository in [&tidechart, &notekeep] {
        fs::create_dir_all(repository).unwrap();
        git(repository, &["init", "--quiet"]);
    }
    committed(&tidechart, "tidechart", "0.9.2", "");
    fs::write(
        tidechart.join("tidechart.install"),
        "post_install() { :; }\n",
    )
    .unwrap();
    committed(
        &tidechart,
        "tidechart",
        "0.9.3",
        "install=tidechart.install\n",
    );
    committed(&notekeep, "notekeep-bin", "2.4.0", "");
    committed(&notekeep, "notekeep-bin", "2.4.1", "");
    let list = mars_pacman::fixtures::desc_tar(OFFERED);
    fs::write(fixtures.join("list.db"), list).unwrap();
    let info = json!({"type": "multiinfo", "results": [
        aur_record("tidechart", "0.9.3-1"),
        aur_record("notekeep-bin", "2.4.1-1"),
    ]});
    fs::write(fixtures.join("info.json"), info.to_string()).unwrap();
}

fn written_programs(bin: &Path, fixtures: &Path) {
    fs::create_dir_all(bin).unwrap();
    for (name, script) in [("pacman", PACMAN), ("curl", CURL), ("git", GIT)] {
        let program = bin.join(name);
        fs::write(&program, spelled_out(script, fixtures)).unwrap();
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    }
}

fn spelled_out(script: &str, fixtures: &Path) -> String {
    script
        .replace("$FIXTURES", &fixtures.display().to_string())
        .replace("$REAL_PATH", &env::var("PATH").unwrap())
}

struct Store {
    child: Child,
    input: ChildStdin,
    lines: Receiver<Value>,
    fixtures: PathBuf,
}

impl Store {
    fn started(test: &str) -> Store {
        Store::started_with(test, |_, _| {})
    }

    fn started_with(test: &str, prepared: impl FnOnce(&Path, &Path)) -> Store {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("aur-{test}"));
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        let (cache, pacman) = (folder.join("cache"), folder.join("pacman"));
        let (fixtures, bin) = (folder.join("fixtures"), folder.join("bin"));
        fs::create_dir_all(cache.join("mars/store")).unwrap();
        fs::write(cache.join("mars/store/catalog-v1.mcat"), catalog_bytes()).unwrap();
        for (name, desc) in INSTALLED {
            let entry = pacman.join("local").join(name);
            fs::create_dir_all(&entry).unwrap();
            fs::write(entry.join("desc"), desc).unwrap();
        }
        written_fixtures(&fixtures);
        let sync = pacman.join(mars_pacman::SYNC_FOLDER);
        fs::create_dir_all(&sync).unwrap();
        let repos = mars_pacman::configured_repos().unwrap();
        fs::copy(
            fixtures.join("list.db"),
            mars_pacman::db_file(&sync, &repos[0]),
        )
        .unwrap();
        written_programs(&bin, &fixtures);
        prepared(&fixtures, &pacman);
        let mut child = Command::new(env!("CARGO_BIN_EXE_mars-store"))
            .arg("serve")
            .env(
                "PATH",
                format!("{}:{}", bin.display(), env::var("PATH").unwrap()),
            )
            .env("XDG_CACHE_HOME", &cache)
            .env("XDG_STATE_HOME", &cache)
            .env("MARS_STORE_PACMAN_DB", &pacman)
            .env("MARS_STORE_HELD", folder.join("held"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (sent, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines() {
                let message = serde_json::from_str(&line.unwrap()).unwrap();
                if sent.send(message).is_err() {
                    return;
                }
            }
        });
        let input = child.stdin.take().unwrap();
        Store {
            child,
            input,
            lines,
            fixtures,
        }
    }

    fn send(&mut self, id: u64, op: &str, args: &Value) {
        let line = json!({"id": id, "op": op, "args": args});
        writeln!(self.input, "{line}").unwrap();
    }

    fn heard<T>(&self, wanted: impl Fn(&Value) -> Option<T>) -> T {
        loop {
            let message = self.lines.recv_timeout(ANSWER_WITHIN).unwrap();
            if let Some(found) = wanted(&message) {
                return found;
            }
        }
    }

    fn answer(&mut self, id: u64, op: &str, args: &Value) -> Value {
        self.send(id, op, args);
        self.heard(|message| {
            let is_answer = message["id"] == id && message["note"].is_null();
            is_answer.then(|| message.clone())
        })
    }

    fn plan(&mut self, id: u64, op: &str, args: &Value) -> Value {
        let answer = self.answer(id, op, args);
        assert!(answer["failed"].is_null(), "{answer}");
        answer["done"]["plan"].clone()
    }

    fn failure(&mut self, id: u64, op: &str, args: &Value) -> Value {
        let answer = self.answer(id, op, args);
        assert!(answer["done"].is_null(), "{answer}");
        answer["failed"].clone()
    }

    fn checked_plan(&mut self, id: u64) -> Value {
        let plan = self.plan(id, "plan", &json!({"kind": "update_all"}));
        self.plan(id + 1, "check_aur", &json!({"plan": plan["id"]}))
    }

    fn times_the_aur_was_asked(&self) -> usize {
        let asked = fs::read_to_string(self.fixtures.join("info-asked")).unwrap();
        asked.lines().count()
    }

    fn finished(mut self) {
        drop(self.input);
        assert!(self.child.wait().unwrap().success());
    }
}

fn texts(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| entry[key].as_str().unwrap().to_string())
        .collect()
}

fn aur_rows(message: &Value) -> Option<Vec<Value>> {
    let note = &message["note"];
    if note["topic"] != "store.installed.rows" {
        return None;
    }
    let rows = note["list"].as_array()?;
    let from_aur: Vec<Value> = rows
        .iter()
        .filter(|row| row["aur"] == true)
        .cloned()
        .collect();
    (!from_aur.is_empty()).then_some(from_aur)
}

#[test]
fn installed_lists_aur_updates_at_once_and_marks_them_once_compared() {
    let mut store = Store::started("installed");
    store.send(1, "follow", &json!({}));
    store.send(2, "watch_aur", &json!({}));
    let first = store.heard(aur_rows);
    assert_eq!(
        texts(&Value::from(first.clone()), "to"),
        ["2.4.1-1", "0.9.3-1"]
    );
    assert!(first.iter().all(|row| row["mark"].is_null()));
    let marked = store.heard(|message| {
        aur_rows(message).filter(|rows| rows.iter().any(|row| !row["mark"].is_null()))
    });
    assert_eq!(marked[1]["id"], "org.example.Tidechart");
    assert_eq!(marked[1]["mark"], "New install script");
    assert!(marked[0]["mark"].is_null());
    store.finished();
}

fn choice(plan: &Value, bases: &[&str]) -> Value {
    json!({"plan": plan["id"], "bases": bases})
}

#[test]
fn update_all_builds_only_the_aur_updates_that_were_chosen() {
    let mut store = Store::started("choose");
    let plan = store.checked_plan(1);
    assert_eq!(plan["aur_checked"], true);
    assert_eq!(plan["aur_checking"], false);
    assert_eq!(plan["aur_unread"], json!([]));
    assert_eq!(plan["aur"], json!([]));
    assert_eq!(texts(&plan["packages"], "name"), ["firefox"]);
    let updates = &plan["aur_updates"];
    assert_eq!(texts(updates, "base"), ["notekeep-bin", "tidechart"]);
    assert_eq!(updates[0]["selected"], true);
    assert_eq!(updates[1]["selected"], false);
    assert_eq!(updates[1]["name"], "Tidechart");
    assert_eq!(updates[1]["mark"], "New install script");

    let refused = store.failure(3, "choose_aur", &choice(&plan, &["skylark"]));
    assert_eq!(refused["code"], "bad_request");

    let chosen = store.plan(4, "choose_aur", &choice(&plan, &["tidechart"]));
    assert_ne!(chosen["id"], plan["id"]);
    assert_eq!(chosen["aur_chosen"], json!(["tidechart"]));
    assert_eq!(texts(&chosen["aur"], "package"), ["tidechart"]);
    assert_eq!(chosen["aur_updates"], plan["aur_updates"]);
    assert_eq!(
        texts(&chosen["packages"], "name"),
        ["firefox", "cmake", "tidechart"]
    );
    assert_eq!(
        texts(&chosen["packages"], "reason"),
        ["update", "build_tool", "update"]
    );
    assert_eq!(chosen["download"], 81_000_000);

    let none = store.plan(5, "choose_aur", &choice(&chosen, &[]));
    assert_eq!(none["aur"], json!([]));
    assert_eq!(none["packages"], plan["packages"]);
    store.finished();
}

#[test]
fn update_all_keeps_the_vaur_filter_across_revisions_and_checks_only_chosen_builds() {
    let mut store = Store::started("filtered");
    let reviews = store.fixtures.join("vaur.json");
    let calls = store.fixtures.join("vaur-asked");
    let original = store.plan(1, "plan", &json!({"kind": "update_all", "vaur": true}));
    let plan = store.plan(2, "check_aur", &json!({"plan": original["id"]}));
    assert_eq!(plan["vaur"], true);
    assert!(!calls.exists());

    let mut review = aur_record("tidechart", "0.9.3-1");
    review["ReviewedBy"] = json!(["alice"]);
    fs::write(
        &reviews,
        json!({"type":"multiinfo","results":[review]}).to_string(),
    )
    .unwrap();
    let accepted = store.plan(3, "choose_aur", &choice(&plan, &["tidechart"]));
    assert_eq!(accepted["aur"][0]["vaur_match"], true);
    assert_eq!(accepted["aur_chosen"], json!(["tidechart"]));
    assert!(!fs::read_to_string(&calls).unwrap().contains("notekeep"));

    let mut unreviewed = choice(&accepted, &["notekeep-bin"]);
    unreviewed["vaur"] = json!(false);
    let refused = store.failure(4, "choose_aur", &unreviewed);
    assert_eq!(refused["code"], "vaur_mismatch");
    fs::remove_file(reviews).unwrap();
    let refused = store.failure(5, "choose_aur", &choice(&plan, &["tidechart"]));
    assert_eq!(refused["code"], "unreachable");
    let repos = store.plan(6, "choose_aur", &choice(&accepted, &[]));
    assert_eq!(repos["aur"], json!([]));
    assert_eq!(repos["packages"], plan["packages"]);
    assert_eq!(repos["vaur"], true);
    store.finished();
}

fn tidechart_blocks_the_update(pacman: &Path, removal: &str) {
    let program = pacman.parent().unwrap().join("bin/pacman");
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in\n\
         *\" -T \"*) exit 0 ;;\n\
         *\" -Rp \"*) {removal} ;;\n\
         *\" -Sup \"*) for path; do :; done\n\
         if [ -e \"$path/local/tidechart-0.9.2-1\" ]; then\n\
         echo \":: installing libtide (2.0-1) breaks dependency 'libtide.so=1-64' required by tidechart\"\n\
         echo 'error: failed to prepare transaction (could not satisfy dependencies)' >&2; exit 1\n\
         fi\n\
         echo 'firefox 146.0-1 extra 80000000' ;;\n\
         *) exit 1 ;;\nesac\n"
    );
    fs::write(program, script).unwrap();
}

#[test]
fn update_all_takes_out_what_blocks_it_and_leaves_aur_updates_for_later() {
    let mut store = Store::started_with("blocked", |_, pacman| {
        tidechart_blocks_the_update(pacman, "echo 'tidechart 0.9.2-1 local 0'");
    });
    let plan = store.plan(1, "plan", &json!({"kind": "update_all"}));
    assert_eq!(
        plan["removes"],
        json!([{"name": "tidechart", "version": "0.9.2-1", "blocks": "libtide", "goes": false,
                "app": false}])
    );
    assert_eq!(texts(&plan["packages"], "name"), ["firefox"]);
    assert_eq!(plan["aur_updates"], json!([]));
    assert_eq!(plan["aur_checking"], false);
    let cache = store.fixtures.parent().unwrap().join("cache/mars/store");
    let left = fs::read_dir(cache).unwrap().any(|entry| {
        let name = entry.unwrap().file_name();
        name.to_string_lossy().starts_with("without-")
    });
    assert!(!left);
    store.finished();
}

#[test]
fn an_app_in_no_repo_that_needs_the_blocker_goes_with_it() {
    let mut store = Store::started_with("blocked-chain", |_, pacman| {
        tidechart_blocks_the_update(
            pacman,
            "case \"$*\" in *notekeep-bin*) exit 0 ;; esac; \
             echo \":: removing tidechart breaks dependency 'tidechart' required by notekeep-bin\"; exit 1",
        );
    });
    let plan = store.plan(1, "plan", &json!({"kind": "update_all"}));
    let removes = &plan["removes"];
    assert_eq!(texts(removes, "name"), ["tidechart", "notekeep-bin"]);
    assert_eq!(removes[1]["blocks"], "tidechart");
    assert_eq!(removes[1]["goes"], true);
    store.finished();
}

#[test]
fn an_install_a_library_update_blocks_updates_the_system_first() {
    let mut store = Store::started_with("install-behind", |_, pacman| {
        let program = pacman.parent().unwrap().join("bin/pacman");
        let script = "#!/bin/sh\ncase \" $* \" in\n\
            *\" -Sp \"*) echo \":: installing libtide (2.0-1) breaks dependency 'libtide=1' required by firefox\"; exit 1 ;;\n\
            *\" -Sup \"*) echo 'firefox 146.0-1 extra 80000000'; echo 'cmake 4.0-1 extra 1000000' ;;\n\
            *) exit 1 ;;\nesac\n";
        fs::write(program, script).unwrap();
    });
    let plan = store.plan(1, "plan", &json!({"kind": "install", "id": "pkg:cmake"}));
    assert_eq!(plan["system_first"]["count"], 1);
    assert_eq!(plan["removes"], json!([]));
    store.finished();
}

#[test]
fn a_blocker_something_else_needs_is_not_offered_for_removal() {
    let mut store = Store::started_with("blocked-needed", |_, pacman| {
        tidechart_blocks_the_update(
            pacman,
            "echo \":: removing tidechart breaks dependency 'tidechart' required by firefox\"; exit 1",
        );
    });
    let failed = store.failure(1, "plan", &json!({"kind": "update_all"}));
    assert_eq!(failed["code"], "pacman_failed");
    assert!(
        failed["msg"]
            .as_str()
            .unwrap()
            .starts_with("Can't update libtide: tidechart needs the version you have now.")
    );
    store.finished();
}

#[test]
fn a_plan_keeps_what_was_shown_under_its_id_after_a_choice() {
    let mut store = Store::started("kept");
    let plan = store.checked_plan(1);
    let chosen = store.plan(3, "choose_aur", &choice(&plan, &["tidechart"]));
    assert_ne!(chosen["id"], plan["id"]);
    let shown_first = store.plan(4, "check_aur", &json!({"plan": plan["id"]}));
    assert_eq!(shown_first, plan);
    store.finished();
}

fn moonchart_needs_the_newer_tidechart(fixtures: &Path, pacman: &Path) {
    let installed = pacman.join("local/moonchart-1.0-1");
    fs::create_dir_all(&installed).unwrap();
    fs::write(
        installed.join("desc"),
        "%NAME%\nmoonchart\n\n%VERSION%\n1.0-1\n\n%BUILDDATE%\n1794117000\n\n%BASE%\nmoonchart\n\n",
    )
    .unwrap();
    let repository = fixtures.join("moonchart.git");
    fs::create_dir_all(&repository).unwrap();
    git(&repository, &["init", "--quiet"]);
    committed(&repository, "moonchart", "1.0", "");
    let needs = "depends=('tidechart>=0.9.3')\n";
    committed(&repository, "moonchart", "1.1", needs);
    fs::write(
        repository.join(".SRCINFO"),
        "pkgbase = moonchart\n\tpkgver = 1.1\n\tpkgrel = 1\n\tarch = any\n\
         \tdepends = tidechart>=0.9.3\n\npkgname = moonchart\n",
    )
    .unwrap();
    git(&repository, &["add", "--all"]);
    git(&repository, &["commit", "--quiet", "--message", "needs"]);
    let info = json!({"type": "multiinfo", "results": [
        aur_record("moonchart", "1.1-1"),
        aur_record("tidechart", "0.9.3-1"),
    ]});
    fs::write(fixtures.join("info.json"), info.to_string()).unwrap();
}

#[test]
fn an_update_goes_only_together_with_the_one_it_needs() {
    let mut store = Store::started_with("needs", moonchart_needs_the_newer_tidechart);
    let plan = store.checked_plan(1);
    let moonchart = &plan["aur_updates"][0];
    assert_eq!(moonchart["base"], "moonchart");
    assert_eq!(moonchart["needs"], json!(["tidechart"]));
    assert_eq!(moonchart["also_builds"][0]["base"], "tidechart");
    assert_eq!(moonchart["also_builds"][0]["update"], true);
    assert_eq!(moonchart["mark"], "New install script");
    let refused = store.failure(3, "choose_aur", &choice(&plan, &["moonchart"]));
    assert_eq!(refused["code"], "bad_request");
    assert!(refused["msg"].as_str().unwrap().contains("Tidechart"));
    let both = store.plan(4, "choose_aur", &choice(&plan, &["moonchart", "tidechart"]));
    assert_eq!(texts(&both["aur"], "base"), ["tidechart", "moonchart"]);
    assert_eq!(both["aur_chosen"], json!(["moonchart", "tidechart"]));
    store.finished();
}

#[test]
fn a_slow_aur_holds_up_no_plan_and_only_the_newest_check_is_kept() {
    let mut store = Store::started("slow");
    let slow = store.fixtures.join("aur-slow");
    fs::write(&slow, "").unwrap();
    let everything = json!({"kind": "update_all"});
    let first = store.plan(1, "plan", &everything);
    assert_eq!(first["aur_checking"], true);
    assert_eq!(first["aur_updates"], json!([]));
    assert_eq!(texts(&first["packages"], "name"), ["firefox"]);
    let refused = store.failure(2, "choose_aur", &choice(&first, &["tidechart"]));
    assert_eq!(refused["code"], "bad_request");
    store.send(3, "check_aur", &json!({"plan": first["id"]}));
    let second = store.plan(4, "plan", &everything);
    assert_eq!(second["aur_checking"], true);

    store.send(5, "check_aur", &json!({"plan": second["id"]}));
    let dropped = store.heard(|message| (message["id"] == 3).then(|| message.clone()));
    assert_eq!(dropped["failed"]["code"], "canceled");
    fs::remove_file(&slow).unwrap();
    let checked = store.heard(|message| (message["id"] == 5).then(|| message.clone()));
    let checked = &checked["done"]["plan"];
    assert_eq!(
        texts(&checked["aur_updates"], "base"),
        ["notekeep-bin", "tidechart"]
    );
    assert_eq!(checked["packages"], second["packages"]);
    assert_eq!(store.times_the_aur_was_asked(), 1);
    store.finished();
}

#[test]
fn the_page_and_the_plan_share_one_look_at_the_aur() {
    let mut store = Store::started("shared");
    store.send(1, "follow", &json!({}));
    store.send(2, "watch_aur", &json!({}));
    let rows = store.heard(|message| {
        aur_rows(message).filter(|rows| rows.iter().any(|row| !row["mark"].is_null()))
    });
    let plan = store.plan(3, "plan", &json!({"kind": "update_all"}));
    assert_eq!(plan["aur_checking"], false);
    let rows = Value::from(rows);
    for key in ["id", "to"] {
        assert_eq!(texts(&plan["aur_updates"], key), texts(&rows, key));
    }
    assert_eq!(store.times_the_aur_was_asked(), 1);
    store.finished();
}

#[test]
fn update_all_goes_on_without_an_aur_that_does_not_answer() {
    let mut store = Store::started("unreached");
    fs::write(store.fixtures.join("aur-down"), "").unwrap();
    let plan = store.checked_plan(1);
    assert_eq!(plan["aur_checked"], false);
    assert_eq!(plan["aur_updates"], json!([]));
    assert_eq!(texts(&plan["packages"], "name"), ["firefox"]);
    store.finished();
}
