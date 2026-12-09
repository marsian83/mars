use std::time::Duration;

use serde_json::json;
use tokio::time::Instant;

use super::board::{Board, EntryId, Moment, Route};
use super::event::{CaptureEvent, event_of, listed};
use super::portal_readers::{Reader, readers};
use super::session::{Kind, Session, SessionId, Share};
use super::tools::{Area, Kept, Tool};
use super::viewer::{Viewer, Watching};

fn screen(target: &str) -> Share {
    Share {
        kind: Kind::Screen,
        target: target.into(),
    }
}

fn app(name: &str) -> Viewer {
    Viewer {
        key: name.to_lowercase(),
        name: Some(name.into()),
        icon: Some(format!("{}-icon", name.to_lowercase())),
    }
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
fn the_portals_readers_are_the_apps_linked_to_its_nodes() {
    let dump = json!([
        {"id": 30, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 500}}},
        {"id": 31, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 777}}},
        {"id": 32, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": "888"}}},
        {"id": 33, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 600, "pipewire.access.portal.app_id": "", "application.process.id": 901}}},
        {"id": 34, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 600, "pipewire.access.portal.app_id": "org.example.Cast", "application.process.id": 2}}},
        {"id": 40, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 30}}},
        {"id": 41, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 31}}},
        {"id": 42, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": "32"}}},
        {"id": 43, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 33}}},
        {"id": 44, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 34}}},
        {"id": 50, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 41}},
        {"id": 51, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 41}},
        {"id": 52, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 42}},
        {"id": 53, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 41, "input-node-id": 40}},
        {"id": 54, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 43}},
        {"id": 55, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 44}},
    ]);
    assert_eq!(
        readers(&dump, 500),
        [
            Reader::Process(777),
            Reader::Process(888),
            Reader::Process(901),
            Reader::Sandboxed("org.example.Cast".to_string()),
        ]
    );
    assert!(readers(&dump, 999).is_empty());
    assert!(readers(&json!({"not": "a list"}), 500).is_empty());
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
    let shown = board.view(true);
    assert_eq!(shown["apps"][0]["name"], "Ghostty");
    assert_eq!(shown["apps"][0]["live"], false);
    assert_eq!(shown["apps"][0]["picture"], true);
    assert_eq!(shown["apps"][0]["stoppable"], false);
    assert_eq!(
        board.next_deadline(),
        Some(start + Duration::from_secs_f64(3.4))
    );

    board.expire(start + Duration::from_secs(2));
    assert_eq!(board.view(true)["apps"].as_array().unwrap().len(), 1);
    board.expire(start + Duration::from_secs_f64(3.4));
    let shown = board.view(true);
    assert!(shown["apps"].as_array().unwrap().is_empty());
    assert_eq!(
        shown["recent"],
        json!([{"key": "ghostty", "name": "Ghostty", "icon": "ghostty-icon", "at": 1000.4, "picture": true}])
    );
    board.expire(start + Duration::from_secs(700));
    assert!(board.view(true)["recent"].as_array().unwrap().is_empty());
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
    let shown = board.view(true);
    let obs = &shown["apps"][0];
    assert_eq!(shown["apps"].as_array().unwrap().len(), 1);
    assert_eq!(obs["live"], true);
    assert_eq!(obs["stoppable"], true);
    assert_eq!(obs["since"], 1000.0);
    assert_eq!(
        obs["shares"],
        json!([{"kind": "screen", "target": "eDP-1"}, {"kind": "window", "target": "Notes"}])
    );
    assert_eq!(board.live_sessions_of("obs"), [SessionId(4), SessionId(5)]);

    board.end(SessionId(4), at(start, 60.0));
    let shown = board.view(true);
    assert_eq!(
        shown["apps"][0]["shares"],
        json!([{"kind": "window", "target": "Notes"}])
    );
    board.end(SessionId(5), at(start, 61.0));
    let shown = board.view(true);
    assert_eq!(shown["apps"][0]["picture"], false);
    assert!(board.live_sessions_of("obs").is_empty());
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
    let shown = board.view(true);
    assert_eq!(shown["apps"][0]["name"], "Zen");
    assert_eq!(shown["apps"][1]["name"], "Discord");
    assert_eq!(shown["apps"][1]["portal"], true);
    assert_eq!(board.live_sessions_of("discord"), [SessionId(9)]);
}

#[test]
fn without_the_plugin_captures_are_counted_by_what_they_show() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start_unnamed(&screen("eDP-1"), at(start, 0.0));
    board.start_unnamed(&screen("eDP-1"), at(start, 1.0));
    board.end_unnamed(&screen("eDP-1"), at(start, 2.0));
    let shown = board.view(false);
    assert_eq!(shown["named"], false);
    assert_eq!(shown["apps"][0]["key"], "unknown");
    assert_eq!(shown["apps"][0]["name"], json!(null));
    assert_eq!(shown["apps"][0]["live"], true);
    assert_eq!(shown["apps"][0]["stoppable"], false);
    board.end_unnamed(&screen("eDP-1"), at(start, 3.0));
    assert_eq!(board.view(false)["apps"][0]["live"], false);
}

#[test]
fn without_the_plugin_a_short_capture_is_not_called_a_picture() {
    let start = Instant::now();
    let mut board = Board::default();
    board.start_unnamed(&screen("eDP-1"), at(start, 0.0));
    board.end_unnamed(&screen("eDP-1"), at(start, 0.5));
    assert_eq!(board.view(false)["apps"][0]["picture"], false);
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
    assert!(board.live_sessions_of("obs").is_empty());
    assert_eq!(board.view(false)["apps"][0]["name"], "OBS");
    board.end_unnamed(&screen("eDP-1"), at(start, 5.0));
    assert_eq!(board.view(false)["apps"][0]["live"], false);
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
    assert_eq!(board.view(true)["apps"].as_array().unwrap().len(), 2);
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
    assert_eq!(board.live_sessions_of("zen"), [SessionId(1)]);
    assert_eq!(board.live_sessions_of("discord"), [SessionId(2)]);
    board.start(
        EntryId::Named(SessionId(3)),
        &screen("DP-1"),
        portal(vec![app("Zen"), app("Discord")]),
        at(start, 2.0),
    );
    assert_eq!(board.live_sessions_of("zen"), [SessionId(1), SessionId(3)]);
}
