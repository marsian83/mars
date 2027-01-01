#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::time::{Duration, Instant};

use common::files::{Tree, Watcher, folder_topic, inotify_fds, inotify_watches, row_names};
use common::{SHORT_WAIT, eventually};
use mars_core_proto::{Role, topic};
use serde_json::json;

const BIG_FOLDER_ENTRIES: usize = 20_000;
const BIG_FOLDER_WAIT: Duration = Duration::from_mins(1);

#[test]
fn folders_come_first_and_names_sort_as_people_read_them() {
    let tree = Tree::new("order");
    let folder = tree.folder("Mixed");
    for name in ["img_10.png", "IMG_2.png", "b.txt", ".hidden", "A.pdf"] {
        fs::write(folder.join(name), "x").unwrap();
    }
    fs::create_dir(folder.join("zeta")).unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let hidden = folder_topic("name", "hidden", "all", &folder);
    watcher.follow(&hidden);
    let names = watcher.names(
        &hidden,
        SHORT_WAIT,
        &["zeta", "A.pdf", "b.txt", "IMG_2.png", "img_10.png"],
    );
    assert_eq!(names.len(), 5);
    let shown = folder_topic("name-desc", "shown", "all", &folder);
    watcher.follow(&shown);
    let names = watcher.names(
        &shown,
        SHORT_WAIT,
        &[
            "zeta",
            "img_10.png",
            "IMG_2.png",
            "b.txt",
            "A.pdf",
            ".hidden",
        ],
    );
    assert_eq!(names.len(), 6);
    let rows = watcher.until(&hidden, SHORT_WAIT, |_| true);
    assert_eq!(rows[0]["kind"], "folder");
    assert_eq!(rows[0]["size"], json!(null));
    assert_eq!(rows[1]["kind"], "pdf");
    assert_eq!(rows[3]["mime"], "image/png");
    assert_eq!(rows[3]["image"], true);
}

#[test]
fn changes_arrive_as_list_diffs_and_the_watch_goes_with_the_last_follower() {
    let tree = Tree::new("diffs");
    let folder = tree.folder("Live");
    fs::write(folder.join("one.txt"), "1").unwrap();
    let core = tree.core(&[]);
    assert_eq!(inotify_fds(core.pid()), 0);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let name = folder_topic("name", "hidden", "all", &folder);
    watcher.follow(&name);
    assert_eq!(watcher.names(&name, SHORT_WAIT, &["one.txt"]).len(), 1);
    assert_eq!(inotify_watches(core.pid()), 1);
    fs::write(folder.join("two.txt"), "2").unwrap();
    fs::rename(folder.join("one.txt"), folder.join("three.txt")).unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    assert_eq!(
        watcher
            .names(&name, SHORT_WAIT, &["sub", "three.txt", "two.txt"])
            .len(),
        3
    );
    fs::remove_file(folder.join("two.txt")).unwrap();
    assert_eq!(
        watcher
            .names(&name, SHORT_WAIT, &["sub", "three.txt"])
            .len(),
        2
    );
    watcher.client.unsub(&[&name]).unwrap();
    eventually(SHORT_WAIT, || inotify_fds(core.pid()) == 0);
}

#[test]
fn a_folder_that_goes_and_comes_back_is_watched_again() {
    let tree = Tree::new("rewatch");
    let folder = tree.folder("Build");
    let later = tree.home.join("Later/Deeper");
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let built = folder_topic("name", "hidden", "all", &folder);
    let waited = folder_topic("name", "hidden", "all", &later);
    watcher.follow(&built);
    watcher.follow(&waited);
    watcher.until(&built, SHORT_WAIT, serde_json::Value::is_array);
    fs::remove_dir(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("out.o"), "o").unwrap();
    assert_eq!(watcher.names(&built, SHORT_WAIT, &["out.o"]).len(), 1);
    fs::create_dir_all(&later).unwrap();
    fs::write(later.join("found.txt"), "f").unwrap();
    assert_eq!(watcher.names(&waited, SHORT_WAIT, &["found.txt"]).len(), 1);
    watcher.client.unsub(&[&built, &waited]).unwrap();
    eventually(SHORT_WAIT, || inotify_fds(core.pid()) == 0);
}

#[test]
fn a_place_says_where_it_is_and_what_is_wrong() {
    let tree = Tree::new("place");
    let folder = tree.folder("Documents/Work");
    fs::write(folder.join("a.txt"), "a").unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let place = topic::join("files.place", &[&folder.to_string_lossy()]);
    watcher.follow(&place);
    let state = watcher.until(&place, SHORT_WAIT, |state| state["loading"] == false);
    assert_eq!(state["count"], 1);
    assert_eq!(state["trash"], "home");
    let free = state["free"].as_u64().unwrap();
    assert!(free <= state["total"].as_u64().unwrap());
    assert_eq!(state["view"], "list");
    assert_eq!(state["crumbs"][0]["name"], "~");
    assert_eq!(state["crumbs"][2]["name"], "Work");
    let missing = topic::join("files.place", &[&tree.home.join("gone").to_string_lossy()]);
    watcher.follow(&missing);
    let state = watcher.until(&missing, SHORT_WAIT, |state| state["loading"] == false);
    assert_eq!(state["error"], "missing");
    assert_eq!(state["exists"], false);
    assert!(state["free"].is_null());
    assert!(state["total"].is_null());
}

#[test]
fn places_list_the_user_dirs_and_pins() {
    let tree = Tree::new("places");
    let pinned = tree.folder("Projects");
    fs::write(
        tree.home.join(".config/gtk-3.0/bookmarks"),
        format!(
            "file://{} Code\nsftp://elsewhere/x\nfile://{}/gone\n",
            pinned.display(),
            tree.home.display()
        ),
    )
    .unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow("files.places/open");
    let places = watcher.until("files.places/open", SHORT_WAIT, |state| {
        state.get("sections").is_some()
    });
    let first: Vec<&str> = places["sections"][0]["places"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(first, ["recent", "home", "documents", "downloads"]);
    assert_eq!(places["sections"][0]["kind"], "places");
    assert_eq!(places["sections"][1]["kind"], "pinned");
    let homes: Vec<bool> = places["sections"][0]["places"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["home"].as_bool().unwrap())
        .collect();
    assert_eq!(homes, [false, true, false, false]);
    assert_eq!(places["sections"][1]["title"], "Pinned");
    assert_eq!(places["sections"][1]["places"][0]["name"], "Code");
    assert_eq!(places["sections"][1]["places"].as_array().unwrap().len(), 1);
    let mut client = core.client(Role::Ctl);
    client
        .call("files.unpin", json!({"path": pinned}))
        .unwrap()
        .unwrap();
    watcher.until("files.places/open", SHORT_WAIT, |state| {
        state["sections"][1]["places"]
            .as_array()
            .unwrap()
            .is_empty()
    });
    let places = watcher.until("files.places/open", SHORT_WAIT, |state| {
        state.get("sections").is_some()
    });
    let titles: Vec<&str> = places["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| section["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Places", "Pinned"]);
}

#[test]
fn renames_never_replace() {
    let tree = Tree::new("renames");
    let folder = tree.folder("Ops");
    fs::write(folder.join("taken.txt"), "keep").unwrap();
    fs::write(folder.join("mine.txt"), "mine").unwrap();
    let core = tree.core(&[]);
    let mut client = core.client(Role::Ctl);
    let refused = client
        .call(
            "files.rename",
            json!({"path": folder.join("mine.txt"), "name": "taken.txt"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "exists");
    assert_eq!(
        fs::read_to_string(folder.join("taken.txt")).unwrap(),
        "keep"
    );
    let bad = client
        .call(
            "files.rename",
            json!({"path": folder.join("mine.txt"), "name": "a/b"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(bad.code, "bad_request");
    let check = client
        .call(
            "files.check_name",
            json!({"folder": folder, "name": "taken.pdf", "original": "taken.txt"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(check["exists"], false);
    assert_eq!(check["extension"], json!({"was": "txt", "now": "pdf"}));
}

#[test]
fn search_finds_names_at_any_depth_ignoring_case() {
    let tree = Tree::new("search");
    let folder = tree.folder("Deep/a/b");
    fs::write(folder.join("Report-final.pdf"), "x").unwrap();
    fs::write(tree.home.join("Deep/report.txt"), "x").unwrap();
    fs::write(tree.home.join("Deep/other.txt"), "x").unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let search = topic::join(
        "files.search",
        &["all", &tree.home.join("Deep").to_string_lossy(), "report"],
    );
    watcher.follow(&search);
    let rows = watcher.until(&search, SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| rows.len() == 2)
    });
    let mut names = row_names(&rows);
    names.sort();
    assert_eq!(names, ["Report-final.pdf", "report.txt"]);
    assert!(rows[0]["where"].as_str().unwrap().starts_with("~/Deep"));
    let narrower = topic::join(
        "files.search",
        &["all", &tree.home.join("Deep").to_string_lossy(), "report-"],
    );
    watcher.follow(&narrower);
    let rows = watcher.until(&narrower, SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| !rows.is_empty())
    });
    assert_eq!(row_names(&rows), ["Report-final.pdf"]);
}

#[test]
fn an_open_search_follows_hidden_files_being_shown_and_hidden() {
    let tree = Tree::new("search-hidden");
    let folder = tree.folder("Deep/.secret");
    fs::write(folder.join("report-kept.txt"), "x").unwrap();
    fs::write(tree.home.join("Deep/report.txt"), "x").unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let search = topic::join(
        "files.search",
        &["all", &tree.home.join("Deep").to_string_lossy(), "report"],
    );
    watcher.follow(&search);
    let finds = |watcher: &mut Watcher, expected: &[&str]| {
        watcher.until(&search, SHORT_WAIT, |rows| {
            let mut names = row_names(rows);
            names.sort();
            names == expected
        });
    };
    finds(&mut watcher, &["report.txt"]);
    for (shown, expected) in [
        (true, &["report-kept.txt", "report.txt"][..]),
        (false, &["report.txt"][..]),
    ] {
        watcher
            .client
            .call("files.hidden", json!({"shown": shown}))
            .unwrap()
            .unwrap();
        finds(&mut watcher, expected);
    }
}

#[test]
fn a_search_with_nothing_typed_is_an_empty_list() {
    let tree = Tree::new("search-empty");
    let folder = tree.folder("Deep");
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let search = topic::join("files.search", &["all", &folder.to_string_lossy()]);
    watcher.follow(&search);
    let rows = watcher.until(&search, SHORT_WAIT, serde_json::Value::is_array);
    assert_eq!(rows, json!([]));
}

#[test]
fn recents_are_the_newest_files_in_the_user_dirs() {
    let tree = Tree::new("recent");
    fs::write(tree.home.join("Documents/old.txt"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    fs::write(tree.home.join("Pictures/Screenshots/shot.png"), "x").unwrap();
    fs::write(tree.home.join("not-a-user-dir.txt"), "x").unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow("files.recent/all");
    let rows = watcher.until("files.recent/all", SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| rows.len() == 2)
    });
    assert_eq!(row_names(&rows), ["shot.png", "old.txt"]);
    assert_eq!(rows[0]["where"], "~/Pictures/Screenshots");
    assert_eq!(rows[0]["fresh"], true);
}

#[test]
fn a_dev_core_lists_but_refuses_to_change_anything() {
    let tree = Tree::new("observe");
    let folder = tree.folder("Look");
    let core = tree.core(&["--observe"]);
    let mut client = core.client(Role::Ctl);
    let refused = client
        .call(
            "files.rename",
            json!({"path": folder.join("x"), "name": "y"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    let resolved = client
        .call("files.resolve", json!({"text": "~/lo"}))
        .unwrap()
        .unwrap();
    assert_eq!(resolved["folders"][0]["name"], "Look");
}

#[test]
fn a_big_folder_lists_and_changes_in_time() {
    let tree = Tree::new("big");
    let folder = tree.folder("Big");
    for at in 0..BIG_FOLDER_ENTRIES {
        fs::write(folder.join(format!("file {at}.txt")), "").unwrap();
    }
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let name = folder_topic("name", "hidden", "all", &folder);
    let started = Instant::now();
    watcher.follow(&name);
    watcher.until(&name, BIG_FOLDER_WAIT, |rows| {
        rows.as_array()
            .is_some_and(|rows| rows.len() == BIG_FOLDER_ENTRIES)
    });
    let listed = started.elapsed();
    let started = Instant::now();
    fs::write(folder.join("file 5000a.txt"), "").unwrap();
    watcher.until(&name, BIG_FOLDER_WAIT, |rows| {
        rows.as_array()
            .is_some_and(|rows| rows.len() == BIG_FOLDER_ENTRIES + 1)
    });
    let changed = started.elapsed();
    println!(
        "20,000 entries: snapshot {listed:?}, one change {changed:?} (150 ms of it coalescing)"
    );
}

#[test]
fn standard_home_folders_lead_in_the_default_order_and_carry_their_key() {
    let tree = Tree::new("special");
    for name in ["Alpha", "Zebra", "Pictures"] {
        fs::create_dir_all(tree.home.join(name)).unwrap();
    }
    fs::write(tree.home.join("aaa.txt"), "x").unwrap();
    let core = tree.core(&[]);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    let by_name = folder_topic("name", "hidden", "all", &tree.home);
    watcher.follow(&by_name);
    let rows = watcher.until(&by_name, SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| rows.len() >= 6)
    });
    let names: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names[..6],
        [
            "Documents",
            "Downloads",
            "Pictures",
            "Alpha",
            "Zebra",
            "aaa.txt"
        ][..]
    );
    assert_eq!(rows[0]["special"], "documents");
    assert_eq!(rows[2]["special"], "pictures");
    assert!(rows[3].get("special").is_none());
    let by_size = folder_topic("size", "hidden", "all", &tree.home);
    watcher.follow(&by_size);
    let rows = watcher.until(&by_size, SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| rows.len() >= 6)
    });
    assert_eq!(rows[0]["name"], "Alpha");
    assert_eq!(rows[1]["special"], "documents");
}

#[test]
fn a_typed_file_path_says_its_target_is_a_file() {
    let tree = Tree::new("resolve-file");
    let folder = tree.folder("Downloads");
    fs::write(folder.join("report.pdf"), "").unwrap();
    fs::create_dir(folder.join("Sub")).unwrap();
    let core = tree.core(&[]);
    let mut client = core.client(Role::Ctl);
    let mut resolved = |typed: String| {
        client
            .call("files.resolve", json!({"text": typed}))
            .unwrap()
            .unwrap()
    };
    let file = resolved(format!("{}/report.pdf", folder.display()));
    assert_eq!(file["target"], json!(folder.join("report.pdf")));
    assert_eq!(
        (&file["folder"], &file["target_is_folder"]),
        (&json!(folder), &json!(false))
    );
    let sub = resolved(format!("{}/Sub", folder.display()));
    assert_eq!(sub["target_is_folder"], json!(true));
}

#[test]
fn typed_dot_parts_fold_into_the_folder_the_file_lands_in() {
    let tree = Tree::new("resolve-dots");
    let folder = tree.folder("Documents");
    fs::create_dir(folder.join("~notes")).unwrap();
    let core = tree.core(&[]);
    let mut client = core.client(Role::Ctl);
    let mut resolved = |ask: serde_json::Value| client.call("files.resolve", ask).unwrap().unwrap();
    for (typed, place, rest) in [
        ("../x", &tree.home, "x"),
        ("../", &tree.home, ""),
        ("./x", &folder, "x"),
        ("./", &folder, ""),
        ("sub/../x", &folder, "x"),
        ("../Documents/./x", &folder, "x"),
        ("~notes/", &folder.join("~notes"), ""),
    ] {
        let answer = resolved(json!({"under": folder, "text": typed}));
        assert_eq!(
            (&answer["folder"], &answer["rest"]),
            (&json!(place), &json!(rest)),
            "{typed}"
        );
    }
    let above_root = resolved(json!({"text": "/../../x"}));
    assert_eq!(
        (&above_root["folder"], &above_root["rest"]),
        (&json!("/"), &json!("x"))
    );
    let home = resolved(json!({"text": "~/../home/./Documents/"}));
    assert_eq!(home["folder"], json!(folder));
    let not_home = resolved(json!({"text": "~notes/x"}));
    assert_eq!(not_home["folder"], serde_json::Value::Null);
}
