use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::thread;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use mars_store_catalog::AurBuild;
use mars_store_catalog::AurPackage;
use mars_store_catalog::Contents;
use mars_store_catalog::Popularity;
use mars_store_catalog::Source;
use mars_store_catalog::Today;
use serde_json::Value;
use serde_json::json;

use super::ANSWER_WITHIN;
use super::Store;

#[path = "plan.rs"]
mod plan;

const AUR_INFO: &str = "https://aur.archlinux.org/rpc/v5/info";
const VAUR_INFO: &str = "https://vaur.butterfly.so/rpc/v5/info";
const AUR: [&str; 7] = [
    "firefox-base",
    "firefox-beta-bin",
    "firefox-esr-bin",
    "firefox-missing",
    "firefox-split",
    "firefox-stale",
    "firefox-unreviewed",
];
const CURL: &str = r#"#!/bin/sh
for url; do :; done
printf '%s\n' "$url" >> "$HOME/requests"
case "$url" in
    https://aur.archlinux.org/rpc/v5/search/*) printf '{"type":"search","results":[]}200'; exit ;;
    https://aur.archlinux.org/rpc/v5/info\?*) reply=aur ;;
    https://vaur.butterfly.so/firefox-esr-bin.git/info/refs) reply=refs ;;
    https://vaur.butterfly.so/firefox-esr-bin.git/objects/*) reply=objects/${url#*/objects/} ;;
    https://vaur.butterfly.so/rpc/v5/info\?*)
        reply=vaur
        : > "$HOME/checking"
        while [ -e "$HOME/hold" ]; do /usr/bin/sleep 0.02; done ;;
    *) exit 6 ;;
esac
exec /usr/bin/cat "$HOME/$reply"
"#;

fn catalog() -> Vec<u8> {
    let mut firefox = super::firefox();
    firefox.search = "firefox web browser unreviewd";
    let mut beta = super::entry(
        "org.example.Beta",
        "firefox-beta-bin",
        3.0,
        "firefox beta bin",
        Vec::new(),
    );
    beta.app.source = Source::Aur;
    let aur = AUR
        .into_iter()
        .map(|name| AurPackage {
            name,
            summary: "Browser",
            popularity: Popularity::from_percent(1.0),
            votes: 10,
            out_of_date: false,
            build: AurBuild::Binary,
        })
        .collect();
    mars_store_catalog::write(&Contents {
        built: SystemTime::now(),
        apps: vec![beta, firefox],
        today: Today::default(),
        aur,
        popularity: Vec::new(),
    })
    .unwrap()
}

fn replies(root: &Path) {
    let mut aur = Vec::new();
    let mut vaur = Vec::new();
    for name in AUR {
        let mut record = json!({"Name": name, "PackageBase": name, "Version": "1.0-1"});
        aur.push(record.clone());
        record["ReviewedBy"] = json!(["reviewer"]);
        match name {
            "firefox-base" => record["PackageBase"] = json!("other"),
            "firefox-missing" => continue,
            "firefox-split" => record["Name"] = json!("other"),
            "firefox-stale" => record["Version"] = json!("1.0-2"),
            "firefox-unreviewed" => record["ReviewedBy"] = json!([]),
            _ => {}
        }
        vaur.push(record);
    }
    vaur.reverse();
    for (service, results) in [("aur", aur), ("vaur", vaur)] {
        let body = json!({"type": "multiinfo", "version": 5, "resultcount": results.len(), "results": results});
        fs::write(root.join(service), format!("{body}200")).unwrap();
    }
}

struct Fixture {
    root: PathBuf,
}

fn program(root: &Path, command: &str, source: &str) {
    let file = root.join("bin").join(command);
    fs::write(&file, source).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Fixture {
    fn new(name: &str) -> Self {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(target).unwrap();
        let root = target.join(format!("vaur-{}-{name}", process::id()));
        fs::create_dir(&root).unwrap();
        for folder in ["bin", "pacman/local", "pacman/sync", "mars/store"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let packages = [("firefox-i18n", "1-1")];
        let db = mars_pacman::db_file(&root.join("pacman/sync"), "extra");
        fs::write(db, mars_pacman::fixtures::sync_db(&packages)).unwrap();
        fs::write(root.join("mars/store/catalog-v1.mcat"), catalog()).unwrap();
        let pacman = "#!/bin/sh\nif [ \"$1\" = --repo-list ]; then echo extra; fi\n";
        program(&root, "pacman-conf", pacman);
        program(&root, "curl", CURL);
        replies(&root);
        Self { root }
    }

    fn store(&self) -> Store {
        let mut store = Store::launched(
            &self.root,
            &[
                ("HOME", &self.root),
                ("MARS_PREFIX", &self.root),
                ("PATH", &self.root.join("bin")),
            ],
        );
        store.call(1, "follow", &json!({}));
        store
    }

    fn check_requests(&self) {
        let calls = fs::read_to_string(self.root.join("requests")).unwrap();
        let mut endpoints = Vec::new();
        for url in calls.lines() {
            let (endpoint, query) = url.split_once('?').unwrap();
            endpoints.push(endpoint);
            let mut names: Vec<_> = query
                .split('&')
                .map(|pair| pair.strip_prefix("arg%5B%5D=").unwrap())
                .collect();
            names.sort_unstable();
            assert_eq!(names, AUR);
        }
        endpoints.sort_unstable();
        assert_eq!(endpoints, [AUR_INFO, VAUR_INFO]);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn names(results: &Value, source: &str) -> Vec<String> {
    let mut names: Vec<_> = ["apps", "packages"]
        .into_iter()
        .flat_map(|key| results[key].as_array().unwrap())
        .filter(|row| row["source"] == source)
        .map(|row| {
            if source == "aur" && results["vaur"] == true {
                assert_eq!(row["vaur_match"], true);
            } else {
                assert_ne!(row["vaur_match"], true);
            }
            row["package"].as_str().unwrap().to_string()
        })
        .collect();
    names.sort_unstable();
    names
}

fn filtered(store: &Store, generation: u64) -> Value {
    let result = store.pushed("store.results", |value| {
        assert_eq!(value["gen"], generation, "{value}");
        assert_eq!(value["vaur"], true);
        value["vaur_pending"] != true
    });
    assert_eq!(names(&result, "repo"), ["firefox", "firefox-i18n"]);
    result
}

#[test]
fn ordinary_searches_and_repo_only_matches_do_not_contact_either_service() {
    let fixture = Fixture::new("opt-in");
    let mut store = fixture.store();
    for args in [
        json!({"gen": 2, "text": "Firefox"}),
        json!({"gen": 3, "text": "Firefox", "vaur": false}),
    ] {
        store.call(args["gen"].as_u64().unwrap(), "query", &args);
        let results = store.pushed("store.results", |value| value["gen"] == args["gen"]);
        assert_ne!(results["vaur"], true);
        assert_eq!(names(&results, "aur"), AUR);
        assert_eq!(names(&results, "repo"), ["firefox", "firefox-i18n"]);
    }
    store.call(
        4,
        "query",
        &json!({"gen": 4, "text": "web browser", "vaur": true}),
    );
    let repo = store.pushed("store.results", |value| {
        value["gen"] == 4 && value["vaur_pending"] != true
    });
    assert_eq!(names(&repo, "repo"), ["firefox"]);
    assert!(names(&repo, "aur").is_empty());
    store.finished();
    assert!(!fixture.root.join("requests").exists());
}

#[test]
fn only_reviewed_aur_apps_and_packages_matching_by_name_base_and_version_survive() {
    let fixture = Fixture::new("matched");
    let mut store = fixture.store();
    store.call(
        2,
        "query",
        &json!({"gen": 2, "text": "FiReFoX", "vaur": true}),
    );
    let pending = store.pushed("store.results", |value| value["gen"] == 2);
    assert_eq!(pending["vaur_pending"], true);
    assert!(names(&pending, "aur").is_empty());
    assert_eq!(names(&pending, "repo"), ["firefox", "firefox-i18n"]);
    let results = filtered(&store, 2);
    assert!(results["vaur_error"].is_null());
    assert_eq!(
        names(&results, "aur"),
        ["firefox-beta-bin", "firefox-esr-bin"]
    );
    assert!(super::ids(&results["apps"], "id").contains(&"org.example.Beta".to_string()));
    assert!(super::ids(&results["packages"], "id").contains(&"pkg:firefox-esr-bin".to_string()));
    store.finished();
    fixture.check_requests();
}

#[test]
fn filtering_the_strongest_package_match_leaves_the_app_heading_first() {
    let fixture = Fixture::new("order");
    let mut store = fixture.store();
    store.call(2, "query", &json!({"gen": 2, "text": "unreviewed"}));
    let all = store.pushed("store.results", |value| value["gen"] == 2);
    assert_eq!(all["packages_first"], true);
    store.call(
        3,
        "query",
        &json!({"gen": 3, "text": "unreviewed", "vaur": true}),
    );
    let checked = store.pushed("store.results", |value| {
        value["gen"] == 3 && value["vaur_pending"] != true
    });
    assert_eq!(names(&checked, "repo"), ["firefox"]);
    assert!(checked["packages"].as_array().unwrap().is_empty());
    assert_eq!(checked["packages_first"], false);
    store.finished();
}

#[test]
fn an_unavailable_review_service_keeps_repo_matches_and_reports_the_error() {
    let fixture = Fixture::new("unavailable");
    fs::write(fixture.root.join("vaur"), "503").unwrap();
    let mut store = fixture.store();
    store.call(
        2,
        "query",
        &json!({"gen": 2, "text": "Firefox", "vaur": true}),
    );
    let results = filtered(&store, 2);
    assert!(
        results["vaur_error"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(names(&results, "aur").is_empty());
    store.finished();
    let calls = fs::read_to_string(fixture.root.join("requests")).unwrap();
    assert_eq!(calls.matches(VAUR_INFO).count(), 1);
}

#[test]
fn clearing_the_search_forgets_the_filtered_results() {
    let fixture = Fixture::new("cleared");
    let mut store = fixture.store();
    store.call(
        2,
        "query",
        &json!({"gen": 2, "text": "firefox", "vaur": true}),
    );
    store.pushed("store.results", |value| value["vaur_pending"] == true);
    store.call(3, "query", &json!({"gen": 0, "text": ""}));
    let cleared = store.pushed("store.results", |value| value["gen"] == 0);
    assert_eq!(cleared["text"], "");
    assert!(cleared["vaur"].is_null());
    assert!(cleared["apps"].as_array().unwrap().is_empty());
    assert!(cleared["packages"].as_array().unwrap().is_empty());
    store.finished();
}

#[test]
fn a_late_reply_cannot_replace_the_newer_search() {
    let fixture = Fixture::new("superseded");
    let hold = fixture.root.join("hold");
    fs::write(&hold, "").unwrap();
    let mut store = fixture.store();
    store.call(
        2,
        "query",
        &json!({"gen": 2, "text": "firefox-esr", "vaur": true}),
    );
    store.pushed("store.results", |value| value["vaur_pending"] == true);
    let deadline = Instant::now() + ANSWER_WITHIN;
    while !fixture.root.join("checking").exists() {
        assert!(Instant::now() < deadline, "the VAUR request never arrived");
        thread::sleep(Duration::from_millis(10));
    }
    store.call(
        3,
        "query",
        &json!({"gen": 3, "text": "Firefox", "vaur": false}),
    );
    let normal = store.pushed("store.results", |value| value["gen"] == 3);
    assert_eq!(names(&normal, "aur"), AUR);
    fs::remove_file(hold).unwrap();
    store.call(
        4,
        "query",
        &json!({"gen": 4, "text": "Firefox", "vaur": true}),
    );
    let latest = filtered(&store, 4);
    assert_eq!(
        names(&latest, "aur"),
        ["firefox-beta-bin", "firefox-esr-bin"]
    );
    store.finished();
}
