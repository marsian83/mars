#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::path::{Path, PathBuf};

use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use serde_json::json;

const FAKE_STORE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/standins/fake_store.py");

fn core_with_a_stand_in_window_and_backend(name: &str, flags: &[&str]) -> (Core, PathBuf) {
    let bin = std::env::temp_dir().join(format!("mars-core-store-{}-{name}", std::process::id()));
    common::remove_dir_if_present(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    common::logging_script(&bin, "mars-ui", "sleep 10");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let core = Core::start_with(
        &[&["--modules", "store"], flags].concat(),
        &[("PATH", path.as_str()), ("MARS_STORE_PROGRAM", FAKE_STORE)],
    );
    (core, bin)
}

#[test]
fn opening_the_store_starts_its_backend_whose_topics_reach_the_hub() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("topics", &[]);
    let mut client = core.client(Role::Ctl);
    client.call("store.open", json!({})).unwrap().unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store")["backend"] == json!("ready")
    });
    let categories = snap(&core.socket(), "store.categories");
    assert_eq!(categories["items"][0]["id"], json!("graphics"));
    let rows = snap(&core.socket(), "store.category/graphics");
    assert_eq!(rows[0]["id"], json!("org.inkscape.Inkscape"));
    assert!(
        common::calls(&bin)
            .iter()
            .any(|call| call.contains("--app store"))
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn opening_or_toggling_the_store_names_the_page_and_counts_the_opens() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("page", &[]);
    let mut client = core.client(Role::Ctl);
    client
        .call("store.open", json!({"page": "installed"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "installed", "opens": 1})
    );
    client.call("store.open", json!({})).unwrap().unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "", "opens": 2})
    );
    client
        .call("store.open", json!({"page": "installed"}))
        .unwrap()
        .unwrap();
    client.call("store.toggle", json!({})).unwrap().unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "", "opens": 4})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_page_taken_by_the_window_is_named_no_more() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("page-taken", &[]);
    let mut client = core.client(Role::Ctl);
    client
        .call("store.open", json!({"page": "installed"}))
        .unwrap()
        .unwrap();
    client
        .call("store.page_taken", json!({"opens": 0}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "installed", "opens": 1})
    );
    client
        .call("store.page_taken", json!({"opens": 1}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "", "opens": 1})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn the_undo_notification_opens_the_store_on_installed() {
    let bin = std::env::temp_dir().join(format!("mars-core-store-{}-undone", std::process::id()));
    common::remove_dir_if_present(&bin);
    let boot_state = bin.join("boot-state");
    std::fs::create_dir_all(&boot_state).unwrap();
    common::logging_script(&bin, "mars-ui", "sleep 10");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let core = Core::start_with(
        &["--modules", "store,undone"],
        &[
            ("PATH", path.as_str()),
            ("MARS_STORE_PROGRAM", FAKE_STORE),
            ("MARS_BOOT_STATE_DIR", boot_state.to_str().unwrap()),
        ],
    );
    let mut client = core.client(Role::Ctl);
    client
        .call("undone.note_answered", json!({"id": 1, "key": "default"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.page") == json!({"page": "installed", "opens": 1})
    });
    common::remove_dir_if_present(&bin);
}

#[test]
fn an_observing_core_denies_running_and_cancelling_but_passes_reads() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("gate", &["--observe"]);
    let mut client = core.client(Role::Ctl);
    client.call("store.open", json!({})).unwrap().unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store")["backend"] == json!("ready")
    });
    for verb in ["store.run", "store.cancel"] {
        let refused = client
            .call(verb, json!({"job": "job-1"}))
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    let plan = client
        .call(
            "store.plan",
            json!({"kind": "install", "id": "org.kde.krita"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(plan["plan"]["kind"], json!("install"));
    let everything = client
        .call("store.plan", json!({"kind": "update_all"}))
        .unwrap()
        .unwrap();
    assert_eq!(everything["plan"]["aur_checking"], json!(true));
    let checked = client
        .call("store.check_aur", json!({"plan": everything["plan"]["id"]}))
        .unwrap()
        .unwrap();
    let choice = |bases: &[&str]| json!({"plan": checked["plan"]["id"], "bases": bases});
    let refused = client
        .call("store.choose_aur", choice(&["tidechart"]))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    let chosen = client
        .call("store.choose_aur", choice(&["libtide", "tidechart"]))
        .unwrap()
        .unwrap();
    assert_ne!(chosen["plan"]["id"], checked["plan"]["id"]);
    assert_eq!(
        chosen["plan"]["aur_chosen"],
        json!(["libtide", "tidechart"])
    );
    assert_eq!(chosen["plan"]["first_aur"][0]["package"], json!("libmoon"));
    assert_eq!(snap(&core.socket(), "store.job"), json!({}));
    common::remove_dir_if_present(&bin);
}

#[test]
fn only_a_stored_plan_reaches_the_backend_from_a_client_that_is_not_the_window() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("window-gate", &[]);
    let mut client = core.client(Role::Ctl);
    client.call("store.open", json!({})).unwrap().unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store")["backend"] == json!("ready")
    });
    for gated in [
        json!({"kind": "firmware", "device": "d", "version": "1"}),
        json!({"plan": "x", "kind": "firmware"}),
    ] {
        let refused = client
            .call("store.run", gated.clone())
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.code, "blocked", "{gated}");
    }
    assert_eq!(snap(&core.socket(), "store.job"), json!({}));
    let started = client
        .call("store.run", json!({"plan": "x"}))
        .unwrap()
        .unwrap();
    assert_eq!(started, json!({"job": "job-1"}));
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_client_cannot_take_the_backends_notes_from_core() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("follow-taken", &[]);
    let mut client = core.client(Role::Ctl);
    client.call("store.open", json!({})).unwrap().unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store")["backend"] == json!("ready")
    });
    for core_only in ["store.follow", "store.watch_firmware", "store.watch_aur"] {
        let refused = client.call(core_only, json!({})).unwrap().unwrap_err();
        assert_eq!(refused.code, "unknown", "{core_only}");
    }
    client.call("store.catalog", json!({})).unwrap().unwrap();
    client
        .call("store.run", json!({"plan": "x"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.job")["id"] == json!("job-1")
    });
    common::remove_dir_if_present(&bin);
}

#[test]
fn following_the_job_keeps_a_backend_without_the_window_until_it_is_left() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("job", &[]);
    let mut follower = core.client(Role::Ctl);
    follower.sub(&["store.job"]).unwrap().unwrap();
    let mut client = core.client(Role::Ctl);
    let plan = client
        .call(
            "store.plan",
            json!({"kind": "packages", "title": "NVIDIA driver", "install": ["nvidia-open"]}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(plan["plan"]["id"], json!("plan-1"));
    assert!(
        !common::calls(&bin)
            .iter()
            .any(|call| call.contains("--app store"))
    );
    drop(follower);
    eventually(LONG_WAIT, || {
        client
            .call("store.plan", json!({"kind": "update_all"}))
            .unwrap()
            .is_err_and(|error| error.code == "unavailable")
    });
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_backend_kept_for_a_job_forgets_the_search_when_the_window_exits() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("search-exit", &[]);
    let hold = core.dir.join("hold-open");
    std::fs::write(&hold, []).unwrap();
    common::logging_script(
        &bin,
        "mars-ui",
        r#"while [ -f "${6%/*}/hold-open" ]; do sleep 0.02; done"#,
    );
    let mut follower = core.client(Role::Ctl);
    follower.sub(&["store.job"]).unwrap().unwrap();
    let mut client = core.client(Role::Ctl);
    client.call("store.open", json!({})).unwrap().unwrap();
    client
        .call(
            "store.query",
            json!({"gen": 7, "text": "ink", "vaur": true}),
        )
        .unwrap()
        .unwrap();
    let results = || snap(&core.socket(), "store.results");
    eventually(LONG_WAIT, || results()["gen"] == 7);
    client.call("store.toggle", json!({})).unwrap().unwrap();
    client.call("store.close", json!({})).unwrap().unwrap();
    assert_eq!(results()["text"], "ink");
    std::fs::remove_file(hold).unwrap();
    eventually(LONG_WAIT, || results()["text"] == "");
    client.call("store.catalog", json!({})).unwrap().unwrap();
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_click_on_the_update_notification_opens_the_store_at_installed() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("update-answered", &[]);
    let mut client = core.client(Role::Ctl);
    client
        .call("store.update_answered", json!({"id": 1, "key": "default"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "store.page"),
        json!({"page": "installed", "opens": 1})
    );
    eventually(LONG_WAIT, || {
        common::calls(&bin)
            .iter()
            .any(|call| call.contains("--app store"))
    });
    common::remove_dir_if_present(&bin);
}

#[test]
fn the_update_notification_is_posted_once_and_withdrawn_after_the_update() {
    let bus = Bus::start(BusKind::Session);
    let core = Core::start_with(
        &["--modules", "store,notify"],
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "notify")["server"] == "owned"
    });
    let mut client = core.client(Role::Ctl);
    for _ in 0..2 {
        client
            .call("store.update_waiting", json!({}))
            .unwrap()
            .unwrap();
    }
    let listed = snap(&core.socket(), "notify.list");
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["summary"], "A Mars update is ready");
    client
        .call("store.update_waiting", json!({"urgent": true}))
        .unwrap()
        .unwrap();
    let listed = snap(&core.socket(), "notify.list");
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["summary"], "An important Mars update is ready");
    for (args, summary) in [
        (json!({"firmware_only": true}), "A firmware update is ready"),
        (
            json!({"urgent": true, "firmware_only": true}),
            "An important firmware update is ready",
        ),
    ] {
        client.call("store.update_waiting", args).unwrap().unwrap();
        let listed = snap(&core.socket(), "notify.list");
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["summary"], summary);
    }
    client
        .call("store.update_done", json!({}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "notify.list") == json!([])
    });
}

#[test]
fn without_notifications_the_update_is_not_said_to_be_posted_or_withdrawn() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("update-unposted", &[]);
    let mut client = core.client(Role::Ctl);
    for verb in ["store.update_waiting", "store.update_done"] {
        assert!(client.call(verb, json!({})).unwrap().is_err(), "{verb}");
    }
    common::remove_dir_if_present(&bin);
}

#[test]
fn an_observing_core_posts_no_update_notification() {
    let (core, bin) = core_with_a_stand_in_window_and_backend("update-observed", &["--observe"]);
    let mut client = core.client(Role::Ctl);
    let refused = client
        .call("store.update_waiting", json!({}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    common::remove_dir_if_present(&bin);
}

fn firmware_waiting_written(folder: &Path, count: u64) {
    std::fs::create_dir_all(folder).unwrap();
    let beside = folder.join("firmware-waiting.part");
    std::fs::write(&beside, json!({ "count": count }).to_string()).unwrap();
    std::fs::rename(&beside, folder.join("firmware-waiting")).unwrap();
}

#[test]
fn waiting_firmware_updates_follow_the_stores_file_while_someone_follows_them() {
    let core = Core::start(&["--modules", "store"]);
    let folder = core.dir.join("state/mars/store");
    let mut follower = core.client(Role::Ctl);
    follower.sub(&["store.firmware_waiting"]).unwrap().unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 0})
    });
    firmware_waiting_written(&folder, 2);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 2})
    });
    std::fs::write(folder.join("firmware-waiting"), "not a count").unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 0})
    });
    firmware_waiting_written(&folder, 1);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 1})
    });
    std::fs::remove_file(folder.join("firmware-waiting")).unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 0})
    });
}

#[test]
fn waiting_firmware_updates_are_read_when_the_topic_is_first_followed() {
    let core = Core::start(&["--modules", "store"]);
    firmware_waiting_written(&core.dir.join("state/mars/store"), 3);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "store.firmware_waiting") == json!({"count": 3})
    });
}
