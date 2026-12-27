#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::time::Duration;

use common::{Core, LONG_WAIT, SHORT_WAIT, eventually, next, snap, until};
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::{FromCore, Msg, Role, ToCore};
use serde_json::{Value, json};

fn is_ok(m: &Msg, id: &str) -> bool {
    matches!(m, FromCore::Ok { id: got, .. } if got == id)
}

#[test]
fn snapshot_then_ordered_patches_without_seq_gaps() {
    let core = Core::start(&[]);
    let mut actor = core.client(Role::Ctl);
    actor
        .call("test.state", json!({"value": {"n": 0, "keep": "x"}}))
        .unwrap()
        .unwrap();
    let mut c = core.client(Role::Ctl);
    c.sub(&["test.state"]).unwrap().unwrap();
    let first = next(&mut c, SHORT_WAIT);
    let FromCore::Snap {
        data,
        seq: Some(seq),
        ..
    } = &first
    else {
        panic!("{first:?}")
    };
    let mut seq = *seq;
    assert_eq!(data.as_ref(), &json!({"n": 0, "keep": "x"}));
    let mut mirror = Mirror::new();
    mirror.apply(&first).unwrap();
    for n in 1..=200 {
        actor
            .call("test.patch", json!({"patch": {"n": n}}))
            .unwrap()
            .unwrap();
    }
    for n in 1..=200u64 {
        let m = next(&mut c, SHORT_WAIT);
        let FromCore::Set { data, seq: s, .. } = &m else {
            panic!("{m:?}")
        };
        assert_eq!(*s, seq + 1, "seq without gaps");
        seq = *s;
        assert_eq!(data.as_ref(), &json!({"n": n}), "only what changed travels");
        mirror.apply(&m).unwrap();
    }
    assert_eq!(
        mirror.get("test.state"),
        Some(&json!({"n": 200, "keep": "x"}))
    );
}

#[test]
fn list_ops_rebuild_the_published_list_fuzzed() {
    let core = Core::start(&[]);
    let mut actor = core.client(Role::Ctl);
    let mut c = core.client(Role::Ctl);
    c.sub(&["test.list"]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    mirror.apply(&next(&mut c, SHORT_WAIT)).unwrap();
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut rnd = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bound = u64::try_from(bound.max(1)).unwrap();
        usize::try_from(state % bound).unwrap()
    };
    let mut rows: Vec<Value> = Vec::new();
    let mut next_id = 0;
    for _ in 0..300 {
        for _ in 0..=rnd(5) {
            match rnd(4) {
                0 => {
                    next_id += 1;
                    rows.insert(
                        rnd(rows.len() + 1),
                        json!({"id": format!("r{next_id}"), "v": rnd(9)}),
                    );
                }
                1 if !rows.is_empty() => {
                    rows.remove(rnd(rows.len()));
                }
                2 if !rows.is_empty() => {
                    let at = rnd(rows.len());
                    rows[at]["v"] = json!(rnd(9));
                }
                _ if rows.len() > 1 => {
                    let row = rows.remove(rnd(rows.len()));
                    rows.insert(rnd(rows.len() + 1), row);
                }
                _ => {}
            }
        }
        actor
            .call("test.list", json!({"rows": rows}))
            .unwrap()
            .unwrap();
    }
    let want = Value::Array(rows);
    while mirror.get("test.list") != Some(&want) {
        let m = next(&mut c, SHORT_WAIT);
        mirror.apply(&m).expect("every op fits and seq has no gap");
    }
    assert_eq!(snap(&core.socket(), "test.list"), want);
}

#[test]
fn effects_come_before_the_reply() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.call("test.state", json!({"value": {"i": -1}}))
        .unwrap()
        .unwrap();
    c.sub(&["test.state", "test.list"]).unwrap().unwrap();
    next(&mut c, SHORT_WAIT);
    next(&mut c, SHORT_WAIT);
    for i in 0..50 {
        let id = format!("e{i}");
        c.send(&ToCore::Cmd {
            id: Some(id.clone()),
            verb: "test.state".into(),
            args: json!({"value": {"i": i}}),
        })
        .unwrap();
        let effect = next(&mut c, SHORT_WAIT);
        assert!(
            matches!(effect, FromCore::Set { .. }),
            "the set first, got {effect:?}"
        );
        assert!(is_ok(&next(&mut c, SHORT_WAIT), &id));
    }
}

#[test]
fn fire_and_forget_is_latest_wins() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.fire("test.sleep", json!({"ms": 300})).unwrap();
    for n in 0..100 {
        c.fire("test.count", json!({"target": "a", "n": n}))
            .unwrap();
        c.fire("test.count", json!({"target": "b", "n": 1000 + n}))
            .unwrap();
    }
    let got = c.call("test.get", json!({})).unwrap().unwrap();
    assert_eq!(
        got["last"],
        json!({"a": 99, "b": 1099}),
        "the newest per target arrives"
    );
    assert!(
        got["seen"].as_u64().unwrap() <= 4,
        "the stale ones were replaced: {got}"
    );
    let before = got["seen"].as_u64().unwrap();
    c.fire("test.sleep", json!({"ms": 200})).unwrap();
    let ids: Vec<String> = (0..5).map(|n| format!("k{n}")).collect();
    for (n, id) in ids.iter().enumerate() {
        c.send(&ToCore::Cmd {
            id: Some(id.clone()),
            verb: "test.count".into(),
            args: json!({"target": "a", "n": n}),
        })
        .unwrap();
    }
    for id in &ids {
        c.reply(id).unwrap().unwrap();
    }
    let got = c.call("test.get", json!({})).unwrap().unwrap();
    assert_eq!(got["seen"].as_u64().unwrap(), before + 5, "{got}");
}

#[test]
fn a_full_mailbox_answers_busy() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.fire("test.sleep", json!({"ms": 500})).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    for i in 0..70 {
        c.send(&ToCore::Cmd {
            id: Some(format!("b{i}")),
            verb: "test.get".into(),
            args: json!({}),
        })
        .unwrap();
    }
    let busy = until(
        &mut c,
        Duration::from_secs(3),
        |m| matches!(m, FromCore::Err { code, .. } if code == "busy"),
    );
    assert!(matches!(busy, FromCore::Err { .. }));
}

fn catching_up_brings_fresh_snapshots_and_the_newest_values(slow: &mut Client) {
    let mut mirror = Mirror::new();
    let mut snaps = 0;
    let mut vals = 0;
    let mut last_val = Value::Null;
    loop {
        let m = next(slow, LONG_WAIT);
        if let FromCore::Snap { topic, .. } = &m
            && topic == "test.state"
        {
            snaps += 1;
        }
        if let FromCore::Val { data, .. } = &m {
            vals += 1;
            last_val = data.clone().into_owned();
        }
        mirror
            .apply(&m)
            .expect("no gap: a dirty topic comes back as a snapshot");
        if mirror.get("test.state").and_then(|v| v.get("i")) == Some(&json!(99))
            && last_val == json!({"i": 999})
        {
            break;
        }
    }
    assert!(
        snaps >= 2,
        "the first snapshot plus a fresh one after catching up (got {snaps})"
    );
    assert!(
        vals < 1000,
        "a stream keeps only its newest unsent value (got {vals})"
    );
}

#[test]
fn a_slow_reader_gets_fresh_snapshots_then_bye_lagging() {
    let core = Core::start(&[]);
    let mut actor = core.client(Role::Ctl);
    let mut slow = core.client(Role::Ctl);
    slow.sub(&["test.state", "test.list", "test.stream"])
        .unwrap()
        .unwrap();
    actor
        .call(
            "test.flood",
            json!({"n": 100, "size": 100_000, "what": "state"}),
        )
        .unwrap()
        .unwrap();
    actor
        .call("test.flood", json!({"n": 1000, "what": "stream"}))
        .unwrap()
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    catching_up_brings_fresh_snapshots_and_the_newest_values(&mut slow);
    slow.sub(&["test.events"]).unwrap().unwrap();
    actor
        .call(
            "test.flood",
            json!({"n": 400, "size": 100_000, "what": "events"}),
        )
        .unwrap()
        .unwrap();
    let bye = until(&mut slow, Duration::from_secs(10), |m| {
        matches!(m, FromCore::Bye { .. })
    });
    assert!(
        matches!(&bye, FromCore::Bye { why, .. } if why == "lagging"),
        "{bye:?}"
    );
    assert!(slow.recv().is_err(), "and the connection closes");
    assert!(actor.call("core.ping", json!({})).unwrap().is_ok());
}

#[test]
fn a_wrong_proto_gets_bye_proto() {
    let core = Core::start(&[]);
    let mut s = UnixStream::connect(core.socket()).unwrap();
    s.write_all(b"{\"t\":\"hello\",\"proto\":2,\"role\":\"ui\"}\n")
        .unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    let m: Msg = serde_json::from_str(&line).unwrap();
    assert!(
        matches!(m, FromCore::Bye { ref why, proto: Some(1) } if why == "proto"),
        "{m:?}"
    );
    line.clear();
    assert_eq!(r.read_line(&mut line).unwrap(), 0, "then it closes");
}

#[test]
fn hello_comes_first_and_roles_are_checked() {
    let core = Core::start(&[]);
    for (first, why) in [
        (r#"{"t":"sub","topics":["x"]}"#, "hello"),
        (r#"{"t":"hello","proto":1,"role":"boss"}"#, "role"),
    ] {
        let mut s = UnixStream::connect(core.socket()).unwrap();
        writeln!(s, "{first}").unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        let m: Msg = serde_json::from_str(&line).unwrap();
        assert!(
            matches!(m, FromCore::Bye { why: ref w, .. } if w == why),
            "{m:?}"
        );
    }
}

#[test]
fn reconnect_after_a_core_restart_resubscribes() {
    let mut core = Core::start(&[]);
    let mut c = core.client(Role::Ui);
    let session = c.welcome.session.clone();
    c.call("test.state", json!({"value": {"v": 1}}))
        .unwrap()
        .unwrap();
    c.sub(&["test.state"]).unwrap().unwrap();
    assert!(matches!(next(&mut c, SHORT_WAIT), FromCore::Snap { .. }));
    core.restart();
    assert!(c.recv().is_err(), "the old connection sees EOF");
    let mut c = core.client(Role::Ui);
    assert_ne!(
        c.welcome.session, session,
        "a new session: forget the cache"
    );
    c.sub(&["test.state"]).unwrap().unwrap();
    let m = next(&mut c, SHORT_WAIT);
    assert!(
        matches!(&m, FromCore::Snap { seq: Some(0), data, .. } if data.as_ref() == &json!({})),
        "{m:?}"
    );
}

#[test]
fn a_panicking_module_restarts_while_others_keep_publishing() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.sub(&["test2.state", "core.modules", "test.state"])
        .unwrap()
        .unwrap();
    let err = c.call("test.panic", json!({})).unwrap().unwrap_err();
    assert_eq!(err.code, "internal");
    let err = c.call("test.get", json!({})).unwrap().unwrap_err();
    assert_eq!(err.code, "unavailable");
    c.call("test2.state", json!({"value": {"alive": true}}))
        .unwrap()
        .unwrap();
    until(
        &mut c,
        Duration::from_secs(2),
        |m| matches!(m, FromCore::Snap { topic, ready: Some(false), data, .. } if topic == "test.state" && data.as_ref() == &json!({})),
    );
    eventually(Duration::from_secs(4), || {
        let rows = snap(&core.socket(), "core.modules");
        rows.as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "test" && r["status"] == "running" && r["restarts"] == 1)
    });
    assert!(
        c.call("test.get", json!({})).unwrap().is_ok(),
        "and it answers again"
    );
    assert!(core.log().contains("test was asked to panic"));
    assert!(
        !core.log().contains("held the loop"),
        "a panic is not a stall"
    );
}

#[test]
fn one_ui_at_a_time() {
    let core = Core::start(&[]);
    let mut a = core.client(Role::Ui);
    a.call("ui.shown", json!({"surfaces": ["bar", "wifi"]}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "ui.shown")["surfaces"],
        json!(["bar", "wifi"])
    );
    let mut b = core.client(Role::Ui);
    let bye = until(&mut a, SHORT_WAIT, |m| matches!(m, FromCore::Bye { .. }));
    assert!(matches!(&bye, FromCore::Bye { why, .. } if why == "replaced"));
    assert_eq!(
        snap(&core.socket(), "ui.shown")["surfaces"],
        json!([]),
        "the old ui's surfaces are released"
    );
    b.call("ui.shown", json!({"surfaces": ["claude"]}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "ui.shown")["surfaces"],
        json!(["claude"])
    );
    drop(b);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "ui.shown") == json!({"surfaces": [], "ui": false})
    });
    let mut ctl = core.client(Role::Ctl);
    assert_eq!(
        ctl.call("ui.shown", json!({"surfaces": ["x"]}))
            .unwrap()
            .unwrap_err()
            .code,
        "denied"
    );
    assert_eq!(ctl.sub(&["ui"]).unwrap().unwrap_err().code, "denied");
}

#[test]
fn prompts_survive_a_ui_reconnect() {
    let core = Core::start(&[]);
    let mut ctl = core.client(Role::Ctl);
    let pid = ctl
        .call("test.prompt", json!({"message": "Say it"}))
        .unwrap()
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut ui = core.client(Role::Ui);
    ui.sub(&["prompts"]).unwrap().unwrap();
    let m = next(&mut ui, SHORT_WAIT);
    assert!(
        matches!(&m, FromCore::Snap { data, .. } if data[0]["id"] == pid.as_str() && data[0]["kind"] == "test")
    );
    drop(ui);
    let mut ui = core.client(Role::Ui);
    ui.sub(&["prompts"]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    mirror.apply(&next(&mut ui, SHORT_WAIT)).unwrap();
    assert_eq!(
        mirror.get("prompts").unwrap()[0]["message"],
        "Say it",
        "still there after the reconnect"
    );
    assert_eq!(
        ctl.call("prompt.answer", json!({"id": pid, "text": "right"}))
            .unwrap()
            .unwrap_err()
            .code,
        "denied"
    );
    let got = ui
        .call("prompt.answer", json!({"id": pid, "text": "wrong"}))
        .unwrap()
        .unwrap();
    assert_eq!(got, json!({"accepted": false}));
    mirror.apply(&next(&mut ui, SHORT_WAIT)).unwrap();
    let row = &mirror.get("prompts").unwrap()[0];
    assert_eq!(
        (row["failed"].as_u64(), row["error"].as_str()),
        (Some(1), Some("Incorrect password, try again"))
    );
    ui.call("prompt.answer", json!({"id": pid, "text": "right"}))
        .unwrap()
        .unwrap();
    mirror.apply(&next(&mut ui, SHORT_WAIT)).unwrap();
    assert_eq!(mirror.get("prompts"), Some(&json!([])));
    assert_eq!(
        ui.call("prompt.cancel", json!({"id": pid}))
            .unwrap()
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[test]
fn the_front_door_routes_words() {
    let core = Core::start(&["--modules", "test,osd,record"]);
    let door = UnixDatagram::unbound().unwrap();
    let send = |words: &[&str]| {
        door.send_to(words.join("\0").as_bytes(), core.front())
            .unwrap()
    };
    let mut watch = core.client(Role::Ctl);
    watch.sub(&["core.front"]).unwrap().unwrap();
    let mut routed = |words: &[&str]| {
        send(words);
        match next(&mut watch, SHORT_WAIT) {
            FromCore::Ev { data, .. } => data["to"].as_str().unwrap().to_string(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(routed(&["ping"]), "nothing");
    assert_eq!(routed(&["send", "osd", "volume", "up"]), "osd");
    assert_eq!(routed(&["send", "bar", "recording"]), "record");
    assert_eq!(
        routed(&["send", "dictate", "level", "0.3"]),
        "dropped",
        "no dictate module in this core"
    );
    assert_eq!(routed(&["frobnicate"]), "unknown");
    assert_eq!(routed(&["toggle", "claude"]), "ui");
    let mut ui = core.client(Role::Ui);
    ui.sub(&["ui"]).unwrap().unwrap();
    let m = next(&mut ui, SHORT_WAIT);
    assert!(
        matches!(&m, FromCore::Ev { channel, ev, data } if channel == "ui" && ev == "ui.toggle" && data.as_ref() == &json!({"panel": "claude", "args": []})),
        "{m:?}"
    );
    send(&["send", "bar", "hide"]);
    let m = next(&mut ui, SHORT_WAIT);
    assert!(
        matches!(&m, FromCore::Ev { ev, data, .. } if ev == "ui.send" && data["args"] == json!(["hide"])),
        "{m:?}"
    );
    for i in 0..20 {
        send(&["open", "wifi", &i.to_string()]);
    }
    for i in 0..20 {
        let m = next(&mut ui, SHORT_WAIT);
        assert!(
            matches!(&m, FromCore::Ev { data, .. } if data["args"] == json!([i.to_string()])),
            "{m:?}"
        );
    }
}

#[test]
fn a_ui_event_with_no_ui_is_dropped_after_5_s() {
    let core = Core::start(&[]);
    let door = UnixDatagram::unbound().unwrap();
    door.send_to(b"toggle\0launcher", core.front()).unwrap();
    std::thread::sleep(Duration::from_millis(5300));
    let mut ui = core.client(Role::Ui);
    ui.sub(&["ui"]).unwrap().unwrap();
    assert!(
        ui.recv_timeout(Duration::from_millis(300))
            .unwrap()
            .is_none()
    );
    assert!(
        core.log()
            .contains("no ui came within 5 s: dropped ui.toggle")
    );
}

#[test]
fn the_stall_detector_names_the_module() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.call("test.block", json!({"ms": 1500})).unwrap().unwrap();
    assert!(
        core.log().contains("module test has held the loop"),
        "{}",
        core.log()
    );
}

#[test]
fn observe_mode_denies_acting() {
    let core = Core::start(&["--observe"]);
    let mut c = core.client(Role::Ctl);
    let err = c.call("test.act", json!({})).unwrap().unwrap_err();
    assert_eq!(err.code, "denied");
    assert!(
        c.call("test.get", json!({})).unwrap().is_ok(),
        "reading still works"
    );
    let rows = snap(&core.socket(), "core.modules");
    assert_eq!(rows[1]["status"], "observe");
    let core = Core::start(&["--observe", "--allow", "test"]);
    let mut c = core.client(Role::Ctl);
    assert!(
        c.call("test.act", json!({})).unwrap().is_ok(),
        "--allow lifts it"
    );
}

#[test]
fn unknown_topics_and_commands_and_bad_lines() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    let err = c.sub(&["test.state", "nope"]).unwrap().unwrap_err();
    assert_eq!(
        (err.code.as_str(), err.detail.unwrap()["topic"].clone()),
        ("unknown", json!("nope"))
    );
    assert!(
        matches!(next(&mut c, SHORT_WAIT), FromCore::Snap { .. }),
        "the known one is still subscribed"
    );
    assert_eq!(
        c.call("nope.verb", json!({})).unwrap().unwrap_err().code,
        "unknown"
    );
    assert_eq!(
        c.call("test.nope", json!({})).unwrap().unwrap_err().code,
        "unknown"
    );
    c.send_raw(b"this is not json\n").unwrap();
    assert!(
        matches!(next(&mut c, SHORT_WAIT), FromCore::Err { id: None, code, .. } if code == "bad_request")
    );
    assert!(
        c.call("core.ping", json!({})).unwrap().is_ok(),
        "the connection goes on"
    );
}

#[test]
fn the_catalog_lists_every_topic_with_its_kind() {
    let core = Core::start(&[]);
    let c = core.client(Role::Ctl);
    let names: Vec<(&str, Value)> = c
        .welcome
        .topics
        .iter()
        .map(|t| (t.name.as_str(), serde_json::to_value(t.kind).unwrap()))
        .collect();
    for want in [
        ("core.info", "state"),
        ("core.modules", "list"),
        ("prompts", "list"),
        ("ui", "events"),
        ("test.stream", "stream"),
    ] {
        assert!(
            names.contains(&(want.0, json!(want.1))),
            "{want:?} in {names:?}"
        );
    }
    assert_eq!(snap(&core.socket(), "core.info")["profile"], "test");
}

#[test]
fn a_command_nobody_answers_times_out_once() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    let t0 = std::time::Instant::now();
    let err = c.call("test.hang", json!({})).unwrap().unwrap_err();
    assert_eq!(err.code, "timeout");
    assert!(
        t0.elapsed() >= Duration::from_millis(290) && t0.elapsed() < Duration::from_secs(2),
        "{:?}",
        t0.elapsed()
    );
    c.send(&ToCore::Cmd {
        id: Some("late".into()),
        verb: "test.hang".into(),
        args: json!({}),
    })
    .unwrap();
    c.call("test.release", json!({})).unwrap().unwrap();
    let m = next(&mut c, SHORT_WAIT);
    assert!(
        matches!(&m, FromCore::Ok { id, data } if id == "late" && data["late"] == true),
        "{m:?}"
    );
    assert!(
        c.recv_timeout(Duration::from_millis(500))
            .unwrap()
            .is_none(),
        "exactly one reply"
    );
}

#[test]
fn a_topic_says_not_ready_until_its_module_publishes() {
    let core = Core::start(&[]);
    let mut c = core.client(Role::Ctl);
    c.sub(&["test.state", "test.list", "core.info"])
        .unwrap()
        .unwrap();
    let mut m = Mirror::new();
    for _ in 0..3 {
        let msg = next(&mut c, SHORT_WAIT);
        if let FromCore::Snap { topic, ready, .. } = &msg {
            assert_eq!(ready.is_some(), topic != "core.info", "{msg:?}");
        }
        m.apply(&msg).unwrap();
    }
    assert!(!m.ready("test.state") && !m.ready("test.list") && m.ready("core.info"));
    c.call("test.state", json!({"value": {"a": 1}}))
        .unwrap()
        .unwrap();
    let msg = next(&mut c, SHORT_WAIT);
    assert!(
        matches!(&msg, FromCore::Snap { ready: None, data, .. } if data.as_ref() == &json!({"a": 1})),
        "a fresh snap: {msg:?}"
    );
    m.apply(&msg).unwrap();
    assert!(m.ready("test.state"));
    c.call("test.patch", json!({"patch": {"b": 2}}))
        .unwrap()
        .unwrap();
    assert!(
        matches!(next(&mut c, SHORT_WAIT), FromCore::Set { .. }),
        "then patches"
    );
}

#[test]
fn topics_with_arguments_live_while_followed() {
    let core = Core::start(&[]);
    let mut a = core.client(Role::Ctl);
    assert!(
        a.welcome.topics.iter().any(|t| t.name == "test.echo/*"),
        "the family is in the catalog"
    );
    let name = mars_core_proto::topic::join("test.echo", &["a/b", "c"]);
    a.sub(&[name.as_str()]).unwrap().unwrap();
    let first = next(&mut a, SHORT_WAIT);
    assert!(
        matches!(
            &first,
            FromCore::Snap {
                ready: Some(false),
                ..
            }
        ),
        "{first:?}"
    );
    let msg = next(&mut a, SHORT_WAIT);
    assert!(
        matches!(&msg, FromCore::Snap { ready: None, data, .. } if data.as_ref() == &json!({"args": ["a/b", "c"]})),
        "{msg:?}"
    );
    let mut b = core.client(Role::Ctl);
    b.sub(&[name.as_str()]).unwrap().unwrap();
    assert!(
        matches!(next(&mut b, SHORT_WAIT), FromCore::Snap { ready: None, .. }),
        "already there"
    );
    a.unsub(&[name.as_str()]).unwrap();
    let mut ctl = core.client(Role::Ctl);
    let got = ctl.call("test.get", json!({})).unwrap().unwrap();
    assert_eq!(
        (got["opened"].clone(), got["closed"].clone()),
        (json!([name]), json!([])),
        "b still follows it"
    );
    drop(b);
    eventually(SHORT_WAIT, || {
        ctl.call("test.get", json!({})).unwrap().unwrap()["closed"] == json!([name])
    });
    assert!(
        !ctl.welcome.topics.iter().any(|t| t.name == name),
        "instances are not in the catalog"
    );
    for bad in ["test.echo/%zz", "test.echo/", "nope.family/x"] {
        assert_eq!(
            ctl.sub(&[bad]).unwrap().unwrap_err().code,
            "unknown",
            "{bad}"
        );
    }
    let mut d = core.client(Role::Ctl);
    d.sub(&["test.echo/again"]).unwrap().unwrap();
    until(&mut d, SHORT_WAIT, |m| {
        matches!(m, FromCore::Snap { ready: None, .. })
    });
    ctl.call("test.panic", json!({})).unwrap().unwrap_err();
    until(&mut d, SHORT_WAIT, |m| {
        matches!(
            m,
            FromCore::Snap {
                ready: Some(false),
                ..
            }
        )
    });
    until(
        &mut d,
        Duration::from_secs(4),
        |m| matches!(m, FromCore::Snap { ready: None, data, .. } if data["args"] == json!(["again"])),
    );
}
