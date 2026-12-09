#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::path::PathBuf;

use common::{Core, LONG_WAIT, eventually, snap};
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
    assert_eq!(snap(&core.socket(), "store.job"), json!({}));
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
