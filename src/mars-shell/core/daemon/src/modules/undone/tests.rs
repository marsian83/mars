use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::future;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::time::Duration;

use mars_core_kit::hub::Hub;
use mars_core_kit::module::Host;
use mars_core_kit::options::Options;
use mars_core_kit::options::Profile;
use tokio::time;

use super::notice::held_count;
use super::*;

const NOTICE: &str = r#"{"updated": "2026-12-08T14:03:00+01:00", "snapshot": 12, "kept": "@undone-20261209-061500"}"#;

#[test]
fn parses_what_mars_undo_writes() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    assert_eq!(undone.kept, "@undone-20261209-061500");
    assert!(Undone::parse("not json").is_none());
    assert!(Undone::parse(r#"{"updated": "x", "kept": ""}"#).is_none());
}

#[test]
fn shows_once_per_undo() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    assert!(undone.is_new(None));
    assert!(undone.is_new(Some("@undone-20261101-000000")));
    assert!(!undone.is_new(Some("@undone-20261209-061500")));
    assert!(!undone.is_new(Some("@undone-20261209-061500\n")));
}

#[test]
fn words_name_the_day_and_the_held_packages() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    let (title, body) = undone.words(0);
    assert_eq!(title, "Your update was undone");
    assert_eq!(
        body,
        "The update of 8 December kept your computer from starting right. It was undone, and your computer is back to how it was before."
    );
    assert!(
        undone
            .words(1)
            .1
            .ends_with(" 1 package waits for a newer version.")
    );
    assert!(
        undone
            .words(3)
            .1
            .ends_with(" 3 packages wait for a newer version.")
    );
}

#[test]
fn an_unknown_date_says_the_last_update() {
    let undone = Undone::parse(r#"{"updated": "unknown", "kept": "@undone-1"}"#).expect("a notice");
    assert!(undone.words(0).1.starts_with("The last update kept"));
}

#[test]
fn the_notice_says_how_many_held_packages_are_installed() {
    let with = r#"{"updated": "x", "snapshot": 3, "kept": "@undone-1", "waiting": 2}"#;
    assert_eq!(Undone::parse(with).expect("a notice").waiting(), Some(2));
    assert_eq!(Undone::parse(NOTICE).expect("a notice").waiting(), None);
}

#[test]
fn held_counts_lines_with_something_on_them() {
    assert_eq!(held_count(""), 0);
    assert_eq!(held_count("linux\t6.1\n\nmesa\t25.0\n"), 2);
}

#[test]
fn an_undo_from_update_history_counts_the_updates() {
    let undid = r#"{"kind": "undid", "kept": "@undone-2", "count": 3, "before": 16, "waiting": 0}"#;
    let (title, body) = Undone::parse(undid).expect("a notice").words(0);
    assert_eq!(title, "3 updates were undone");
    assert!(body.ends_with("You can redo it in Update History."));
    let one =
        Undone::parse(r#"{"kind": "undid", "kept": "@undone-3", "count": 1}"#).expect("a notice");
    let (title, body) = one.words(2);
    assert_eq!(title, "The update was undone");
    assert!(body.ends_with(" 2 packages wait for a newer version."));
}

#[test]
fn a_redo_says_redone() {
    let redo = r#"{"kind": "undid", "kept": "@undone-4", "count": 1, "redo": true}"#;
    let redone = Undone::parse(redo).expect("a notice");
    assert!(!redone.holds_packages());
    let (title, body) = redone.words(2);
    assert_eq!(title, "The update was redone");
    assert_eq!(
        body,
        "Apps and system settings are back to how they were before you undid it."
    );
}

#[test]
fn an_undo_that_did_not_happen_holds_nothing() {
    let not_undone = r#"{"kind": "not-undone", "kept": "not-undone-20261209-061500"}"#;
    let undone = Undone::parse(not_undone).expect("a notice");
    assert!(!undone.holds_packages());
    let (title, body) = undone.words(4);
    assert_eq!(title, "Nothing was undone");
    assert!(!body.contains("package"));
    assert!(Undone::parse(NOTICE).expect("a notice").holds_packages());
}

struct Notifications;

impl Module for Notifications {
    fn id(&self) -> &'static str {
        "notify"
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(future::pending())
    }
}

fn session() -> Ctx {
    let opts = Arc::new(Options {
        profile: Profile::Test,
        dir: PathBuf::new(),
        socket: PathBuf::new(),
        front: PathBuf::new(),
        pidfile: PathBuf::new(),
        observe: false,
        allow: BTreeSet::new(),
        modules: None,
        die_with_parent: false,
        stall_check: Duration::from_secs(1),
    });
    let hub = Hub::new(&opts);
    hub.declare_core_topics();
    let modules: [Arc<dyn Module>; 2] = [Arc::new(Notifications), Arc::new(UndoneNotice)];
    for module in &modules {
        hub.declare_module(module);
    }
    let mail = hub.mailbox("undone").unwrap();
    Ctx::new("undone", &Host { hub, opts }, mail)
}

#[tokio::test]
async fn a_boot_notice_retries_until_notify_accepts_it_and_then_stays_seen() {
    let folder = env::temp_dir().join(format!("mars-core-undone-{}", process::id()));
    fs::create_dir(&folder).unwrap();
    let seen = folder.join("seen");
    let watch = StateFileWatch::new(folder.clone(), NOTICE_FILE).unwrap();
    fs::write(watch.path(), NOTICE).unwrap();
    let ctx = session();
    let notify = ctx.hub.mailbox("notify").unwrap();
    notify.set_running(false);
    assert!(show_once(&ctx, &watch, &seen).await.is_some());
    assert!(!seen.exists());
    notify.set_running(true);
    for accepted in [false, true] {
        let answer = async {
            let cmd = time::timeout(Duration::from_secs(2), notify.recv())
                .await
                .unwrap();
            assert_eq!(cmd.verb, "notify.post");
            assert_eq!(cmd.args["key"], "undone:@undone-20261209-061500");
            assert_eq!(cmd.args["answer_to"], ANSWERED);
            assert!(!seen.exists());
            if accepted {
                cmd.reply.ok(json!({"id": 1}));
            }
        };
        let (retry, ()) = tokio::join!(show_once(&ctx, &watch, &seen), answer);
        assert_eq!(retry.is_some(), !accepted);
        assert_eq!(seen.exists(), accepted);
    }
    assert_eq!(
        fs::read_to_string(&seen).unwrap(),
        "@undone-20261209-061500"
    );
    assert!(show_once(&ctx, &watch, &seen).await.is_none());
    assert!(notify.drain().is_empty());
    fs::remove_dir_all(&folder).unwrap();
}
