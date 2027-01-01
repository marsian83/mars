use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::board::{Board, EntryId, Route};
use super::event::{CaptureEvent, event_of, listed};
use super::session::{Kind, Session, SessionId, Share};
use super::shot_notes::Shot;
use super::tools::{Area, Kept, Tool};
use super::viewer::Watching;
use crate::util::browser_sites::Browser;
use crate::util::viewers::{Moment, Site, Viewer};

fn screen(target: &str) -> Share {
    Share {
        kind: Kind::Screen,
        target: target.into(),
    }
}

fn app(name: &str) -> Viewer {
    Viewer::named(name.into(), Some(format!("{}-icon", name.to_lowercase())))
}

fn zen() -> Viewer {
    Viewer {
        browser: Some(Browser {
            pid: 4242,
            socket: "/run/zen/4242.sock".into(),
        }),
        ..app("Zen")
    }
}

fn at_site(name: &str, tabs: &[&str]) -> Viewer {
    zen().at_site(&Site {
        name: name.into(),
        tabs: tabs.iter().map(|tab| (*tab).into()).collect(),
        icon: None,
    })
}

fn share_by_zen(board: &mut Board, id: u64, now: Moment) {
    board.start(
        EntryId::Named(SessionId(id)),
        &screen("eDP-1"),
        Watching {
            route: Route::Direct,
            viewers: vec![zen()],
        },
        now,
    );
}

fn live_keys(board: &Board) -> Vec<String> {
    board.view(true, true)["apps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|app| app["live"] == json!(true))
        .map(|app| app["key"].as_str().unwrap().to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn at(start: Instant, seconds: f64) -> Moment {
    Moment {
        at: start + Duration::from_secs_f64(seconds),
        wall: 1000.0 + seconds,
    }
}

#[test]
fn the_plugin_says_who_starts_and_stops() {
    assert_eq!(
        event_of("marscapture>>start,7,4242,98765,4000,window,Notes, draft 2"),
        Some(CaptureEvent::Started(Session {
            id: SessionId(7),
            pid: 4242,
            started: 98765,
            parent: 4000,
            share: Share {
                kind: Kind::Window,
                target: "Notes, draft 2".into()
            },
            lineage: Vec::new(),
        }))
    );
    assert_eq!(
        event_of("marscapture>>stop,7"),
        Some(CaptureEvent::Stopped(SessionId(7)))
    );
    assert_eq!(
        event_of("marscapture>>gone"),
        Some(CaptureEvent::PluginGone)
    );
    assert_eq!(event_of("marscapture>>start,x,1,5,1,monitor,eDP-1"), None);
}

#[test]
fn hyprlands_own_event_counts_without_naming_anyone() {
    assert_eq!(
        event_of("screencastv2>>1,monitor,eDP-1"),
        Some(CaptureEvent::UnnamedStarted(screen("eDP-1")))
    );
    assert_eq!(
        event_of("screencastv2>>0,region,eDP-1"),
        Some(CaptureEvent::UnnamedStopped(Share {
            kind: Kind::Area,
            target: "eDP-1".into()
        }))
    );
    assert_eq!(event_of("configreloaded>>"), Some(CaptureEvent::Reloaded));
    assert_eq!(event_of("screencast>>1,0"), None);
    assert_eq!(event_of("workspace>>2"), None);
}

#[test]
fn a_start_line_core_cant_read_is_still_a_capture_by_someone_unknown() {
    let old = Session::parsed("3,4242,monitor,eDP-1").unwrap();
    assert_eq!((old.id, old.pid, old.started), (SessionId(3), 0, 0));
    assert_eq!(old.share, screen("eDP-1"));
    let new_kind = Session::parsed("4,4242,98765,1,hologram,eDP-1").unwrap();
    assert_eq!(
        (new_kind.id, new_kind.pid, new_kind.share.kind),
        (SessionId(4), 0, Kind::Screen)
    );
    assert_eq!(Session::parsed("x,4242,98765,1,monitor,eDP-1"), None);
}

#[test]
fn a_client_core_could_not_verify_has_no_lineage() {
    let unverified = Session::parsed("1,0,0,0,monitor,eDP-1").unwrap().traced();
    assert!(unverified.lineage.is_empty());
    let gone = Session::parsed("1,4242,0,1,monitor,eDP-1")
        .unwrap()
        .traced();
    assert!(gone.lineage.is_empty());
    let verified = Session::parsed("1,4242,98765,0,monitor,eDP-1")
        .unwrap()
        .traced();
    assert_eq!(verified.lineage.len(), 1);
    assert_eq!(
        (verified.lineage[0].pid, verified.lineage[0].started),
        (4242, 98765)
    );
}

#[test]
fn the_list_is_the_start_lines_of_live_captures() {
    let sessions = listed("start,1,10,5,1,monitor,eDP-1\nstart,2,11,6,1,workspace,3\nnoise\n");
    let ids: Vec<u64> = sessions.iter().map(|session| session.id.0).collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(sessions[1].share.kind, Kind::Workspace);
    assert!(listed("").is_empty());
}

#[test]
fn the_capture_keys_words_name_one_tool_each() {
    assert_eq!(
        Tool::said(&["screenshot"]),
        Some(Tool::Screenshot(Area::Region, Kept::InPictures))
    );
    assert_eq!(
        Tool::said(&["screenshot", "window", "--clipboard"]),
        Some(Tool::Screenshot(Area::Window, Kept::OnlyInClipboard))
    );
    assert_eq!(
        Tool::said(&["record", "--clipboard"]),
        Some(Tool::Record(Kept::OnlyInClipboard))
    );
    assert_eq!(Tool::said(&["pick-color"]), Some(Tool::PickColor));
    for wrong in [
        &["screenshot", "everything"][..],
        &["screenshot", "region", "screen"],
        &["record", "now"],
        &["pick-color", "--clipboard"],
        &["grim"],
        &[],
    ] {
        assert_eq!(Tool::said(wrong), None, "{wrong:?}");
    }
}

#[test]
fn a_taken_screenshot_is_told_by_how_it_was_kept_and_a_whole_path() {
    let saved = Shot::said(&["taken", "saved", "/tmp/a b.png"]);
    let copied = Shot::said(&["taken", "copied", "/tmp/a b.png"]);
    assert!(saved.is_some() && copied.is_some());
    assert_ne!(saved, copied);
    let whatever_is_said_of_its_window = [
        &["12", "A%20page", "3,4"][..],
        &["12", "A%20page"],
        &["12", ""],
        &["12"],
        &["-1", "A%20page"],
    ];
    for window in whatever_is_said_of_its_window {
        let words = [&["taken", "saved", "/tmp/a.png"], window].concat();
        assert!(Shot::said(&words).is_some(), "{window:?}");
    }
    for wrong in [
        &["taken", "saved", "a.png"][..],
        &["taken", "saved"],
        &["taken", "/tmp/a.png"],
        &["screenshot", "saved", "/tmp/a.png"],
    ] {
        assert_eq!(Shot::said(wrong), None, "{wrong:?}");
    }
}

#[test]
fn the_capture_commands_take_an_area_and_the_clipboard() {
    assert_eq!(
        Tool::asked("capture.screenshot", &json!({"area": "screen"})).unwrap(),
        Tool::Screenshot(Area::Screen, Kept::InPictures)
    );
    assert_eq!(
        Tool::asked("capture.record", &json!({"clipboard": true})).unwrap(),
        Tool::Record(Kept::OnlyInClipboard)
    );
    assert_eq!(
        Tool::asked("capture.pick_color", &json!({})).unwrap(),
        Tool::PickColor
    );
    assert_eq!(
        Tool::asked("capture.screenshot", &json!({"area": "all"}))
            .unwrap_err()
            .code,
        "bad_request"
    );
}

#[test]
fn a_single_picture_is_held_then_remembered() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start(
        EntryId::Named(SessionId(1)),
        &screen("eDP-1"),
        Watching {
            route: Route::Direct,
            viewers: vec![app("Ghostty")],
        },
        at(start, 0.0),
    );
    board.end(SessionId(1), at(start, 0.4));
    let shown = board.view(true, true);
    assert_eq!(shown["apps"][0]["name"], "Ghostty");
    assert_eq!(shown["apps"][0]["live"], false);
    assert_eq!(shown["apps"][0]["picture"], true);
    assert_eq!(shown["apps"][0]["stoppable"], false);
    assert_eq!(
        board.next_deadline(),
        Some(start + Duration::from_secs_f64(3.4))
    );

    board.expire(start + Duration::from_secs(2));
    assert_eq!(board.view(true, true)["apps"].as_array().unwrap().len(), 1);
    board.expire(start + Duration::from_secs_f64(3.4));
    let shown = board.view(true, true);
    assert!(shown["apps"].as_array().unwrap().is_empty());
    assert_eq!(
        shown["recent"],
        json!([{
            "key": "ghostty", "name": "Ghostty", "icon": "ghostty-icon", "site": null, "site_icon": null,
            "browser": null, "tabs": [], "at": 1000.4, "picture": true,
        }])
    );
    board.expire(start + Duration::from_secs(700));
    assert!(
        board.view(true, true)["recent"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(board.next_deadline(), None);
}

#[test]
fn a_recording_is_live_and_stoppable_until_it_ends() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start(
        EntryId::Named(SessionId(4)),
        &screen("eDP-1"),
        Watching {
            route: Route::Direct,
            viewers: vec![app("OBS")],
        },
        at(start, 0.0),
    );
    board.start(
        EntryId::Named(SessionId(5)),
        &Share {
            kind: Kind::Window,
            target: "Notes".into(),
        },
        Watching {
            route: Route::Direct,
            viewers: vec![app("OBS")],
        },
        at(start, 1.0),
    );
    let shown = board.view(true, true);
    let obs = &shown["apps"][0];
    assert_eq!(shown["apps"].as_array().unwrap().len(), 1);
    assert_eq!(obs["live"], true);
    assert_eq!(obs["stoppable"], true);
    assert_eq!(obs["since"], 1000.0);
    assert_eq!(
        obs["shares"],
        json!([{"kind": "screen", "target": "eDP-1"}, {"kind": "window", "target": "Notes"}])
    );
    assert_eq!(board.stops_of("obs").sessions, [SessionId(4), SessionId(5)]);

    board.end(SessionId(4), at(start, 60.0));
    let shown = board.view(true, true);
    assert_eq!(
        shown["apps"][0]["shares"],
        json!([{"kind": "window", "target": "Notes"}])
    );
    board.end(SessionId(5), at(start, 61.0));
    let shown = board.view(true, true);
    assert_eq!(shown["apps"][0]["picture"], false);
    assert!(board.stops_of("obs").sessions.is_empty());
}

#[test]
fn a_portal_share_shows_every_app_reading_it() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start(
        EntryId::Named(SessionId(9)),
        &screen("DP-1"),
        Watching {
            route: Route::Portal,
            viewers: vec![app("Zen"), app("Discord")],
        },
        at(start, 0.0),
    );
    let shown = board.view(true, true);
    assert_eq!(shown["apps"][0]["name"], "Zen");
    assert_eq!(shown["apps"][1]["name"], "Discord");
    assert_eq!(shown["apps"][1]["portal"], true);
    assert_eq!(board.stops_of("discord").sessions, [SessionId(9)]);
}

#[test]
fn without_the_plugin_captures_are_counted_by_what_they_show() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start_unnamed(&screen("eDP-1"), at(start, 0.0));
    board.start_unnamed(&screen("eDP-1"), at(start, 1.0));
    board.end_unnamed(&screen("eDP-1"), at(start, 2.0));
    let shown = board.view(false, true);
    assert_eq!(shown["named"], false);
    assert_eq!(shown["apps"][0]["key"], "unknown");
    assert_eq!(shown["apps"][0]["name"], json!(null));
    assert_eq!(shown["apps"][0]["live"], true);
    assert_eq!(shown["apps"][0]["stoppable"], false);
    board.end_unnamed(&screen("eDP-1"), at(start, 3.0));
    assert_eq!(board.view(false, true)["apps"][0]["live"], false);
}

#[test]
fn without_the_plugin_a_short_capture_is_not_called_a_picture() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start_unnamed(&screen("eDP-1"), at(start, 0.0));
    board.end_unnamed(&screen("eDP-1"), at(start, 0.5));
    assert_eq!(board.view(false, true)["apps"][0]["picture"], false);
}

#[test]
fn a_plugin_that_leaves_hands_its_captures_to_hyprlands_count() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start(
        EntryId::Named(SessionId(2)),
        &screen("eDP-1"),
        Watching {
            route: Route::Direct,
            viewers: vec![app("OBS")],
        },
        at(start, 0.0),
    );
    board.unname_live();
    assert!(board.stops_of("obs").sessions.is_empty());
    assert_eq!(board.view(false, true)["apps"][0]["name"], "OBS");
    board.end_unnamed(&screen("eDP-1"), at(start, 5.0));
    assert_eq!(board.view(false, true)["apps"][0]["live"], false);
}

#[test]
fn a_plugin_list_ends_what_it_no_longer_lists() {
    let start = Instant::now();
    let mut board = Board::default();
    for id in [1, 2] {
        board.start(
            EntryId::Named(SessionId(id)),
            &screen("eDP-1"),
            Watching {
                route: Route::Direct,
                viewers: vec![app(&format!("App{id}"))],
            },
            at(start, 0.0),
        );
    }
    board.end_named_except(&[SessionId(2)], at(start, 10.0));
    assert!(!board.knows(SessionId(1)));
    assert!(board.knows(SessionId(2)));
    board.drop_unnamed();
    assert_eq!(board.view(true, true)["apps"].as_array().unwrap().len(), 2);
}

#[test]
fn a_new_portal_share_is_credited_to_the_app_that_just_joined() {
    let start = Instant::now();
    let mut board = Board::default();
    let portal = |viewers| Watching {
        route: Route::Portal,
        viewers,
    };
    board.start(
        EntryId::Named(SessionId(1)),
        &screen("DP-1"),
        portal(vec![app("Zen")]),
        at(start, 0.0),
    );
    board.start(
        EntryId::Named(SessionId(2)),
        &screen("DP-1"),
        portal(vec![app("Zen"), app("Discord")]),
        at(start, 1.0),
    );
    assert_eq!(board.stops_of("zen").sessions, [SessionId(1)]);
    assert_eq!(board.stops_of("discord").sessions, [SessionId(2)]);
    board.start(
        EntryId::Named(SessionId(3)),
        &screen("DP-1"),
        portal(vec![app("Zen"), app("Discord")]),
        at(start, 2.0),
    );
    assert_eq!(board.stops_of("zen").sessions, [SessionId(1), SessionId(3)]);
}

#[test]
fn a_browser_share_split_into_its_sites_ends_whole_once_unnamed() {
    let start = Instant::now();
    let mut board = Board::default();
    share_by_zen(&mut board, 1, at(start, 0.0));
    let named = [
        at_site("meet.example", &["3"]),
        at_site("docs.example", &["4"]),
    ];
    board.rename(EntryId::Named(SessionId(1)), &zen(), &named, at(start, 1.0));
    assert_eq!(live_keys(&board), ["zen/docs.example", "zen/meet.example"]);
    board.unname_live();
    board.rename(EntryId::Unnamed(1), &zen(), &named, at(start, 2.0));
    assert_eq!(live_keys(&board).len(), 2);
    board.end_unnamed(&screen("eDP-1"), at(start, 3.0));
    assert!(live_keys(&board).is_empty());
}

#[test]
fn a_site_row_stops_its_own_shares_whole_and_its_tabs_in_shared_ones() {
    let start = Instant::now();
    let mut board = Board::default();
    share_by_zen(&mut board, 1, at(start, 0.0));
    let one = [at_site("meet.example", &["3"])];
    board.rename(EntryId::Named(SessionId(1)), &zen(), &one, at(start, 1.0));
    let alone = board.stops_of("zen/meet.example");
    assert_eq!(alone.sessions, [SessionId(1)]);
    assert!(alone.tabs.is_empty());
    share_by_zen(&mut board, 2, at(start, 2.0));
    let two = [
        at_site("meet.example", &["3"]),
        at_site("docs.example", &["4"]),
    ];
    for id in [1, 2] {
        board.rename(EntryId::Named(SessionId(id)), &zen(), &two, at(start, 3.0));
    }
    let zen_browser = zen().browser.unwrap();
    for (key, tab) in [("zen/meet.example", "3"), ("zen/docs.example", "4")] {
        let stops = board.stops_of(key);
        assert!(stops.sessions.is_empty(), "{key} shares its captures");
        assert_eq!(stops.tabs, [(zen_browser.clone(), tab.to_string())]);
    }
    let view = board.view(true, true);
    let stoppable: Vec<&Value> = view["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| &app["stoppable"])
        .collect();
    assert_eq!(stoppable, [&json!(true), &json!(true)]);
}

#[test]
fn a_site_opened_in_another_tab_keeps_its_row() {
    let start = Instant::now();
    let mut board = Board::default();
    share_by_zen(&mut board, 1, at(start, 0.0));
    let id = EntryId::Named(SessionId(1));
    board.rename(
        id,
        &zen(),
        &[at_site("meet.example", &["3"])],
        at(start, 1.0),
    );
    let both = [at_site("meet.example", &["3", "5"])];
    board.rename(id, &zen(), &both, at(start, 2.0));
    let apps = board.view(true, true)["apps"].clone();
    assert_eq!(apps.as_array().unwrap().len(), 1);
    assert_eq!(apps[0]["since"], json!(1000.0));
    assert_eq!(apps[0]["tabs"], json!(["3", "5"]));
}

#[test]
fn two_unnamed_browser_shares_end_one_at_a_time() {
    let start = Instant::now();
    let mut board = Board::default();
    let named = [at_site("meet.example", &["3"])];
    for id in [1, 2] {
        share_by_zen(
            &mut board,
            id,
            at(start, f64::from(u8::try_from(id).unwrap())),
        );
        board.rename(
            EntryId::Named(SessionId(id)),
            &zen(),
            &named,
            at(start, 2.5),
        );
    }
    board.unname_live();
    board.end_unnamed(&screen("eDP-1"), at(start, 3.0));
    assert_eq!(live_keys(&board), ["zen/meet.example"]);
    board.end_unnamed(&screen("eDP-1"), at(start, 4.0));
    assert!(live_keys(&board).is_empty());
}

#[test]
fn a_site_that_leaves_soon_after_joining_a_long_share_took_no_picture() {
    let start = Instant::now();
    let mut board = Board::default();
    share_by_zen(&mut board, 1, at(start, 0.0));
    let id = EntryId::Named(SessionId(1));
    board.rename(
        id,
        &zen(),
        &[at_site("meet.example", &["3"])],
        at(start, 1.0),
    );
    let both = [
        at_site("meet.example", &["3"]),
        at_site("docs.example", &["4"]),
    ];
    board.rename(id, &zen(), &both, at(start, 60.0));
    board.rename(
        id,
        &zen(),
        &[at_site("meet.example", &["3"])],
        at(start, 60.5),
    );
    let apps = board.view(true, true)["apps"].clone();
    let docs = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|app| app["key"] == "zen/docs.example")
        .unwrap();
    assert_eq!(docs["picture"], false);
}
