#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::time::Duration;

use common::demo::{Follow, Home, MethodCall, SLACK, Setup};
use common::{eventually, until};
use mars_core_proto::FromCore;
use mars_core_proto::Role;
use serde_json::{Value, json};

const GENERAL: &str = "inbox.thread/Slack/C0GENERAL";
const THREADS: &str = "inbox.thread/Slack/~threads";
const ACTIVITY: &str = "inbox.thread/Slack/~activity";
const ACCOUNTS: &str = "inbox.accounts";
const OVERVIEW: &str = "inbox.overview";
const ALL: &str = "inbox.chats/all";
const OWN_VIEW: &str = "inbox.chats/Slack";
const LAUNCH: &str = "Launch checklist is in the doc :partyparrot: who takes QA?";
const MOVED: &str = "Icons moved to #design, ship it :shipit:";
const ASKED_AGAIN_WITHIN: u64 = 15;
const TYPING_TAKEN_BACK: Duration = Duration::from_secs(7);

fn row_saying(ui: &Follow, topic: &str, text: &str) -> Value {
    ui.get(topic)
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["text"] == text).cloned())
        .unwrap_or(Value::Null)
}

fn replies_topics(parent: &str) -> (String, String) {
    (
        format!("inbox.replies/Slack/C0GENERAL/{parent}"),
        format!("inbox.replies_head/Slack/C0GENERAL/{parent}"),
    )
}

fn told(calls: &[MethodCall], member: &str, args: &str) -> bool {
    times_told(calls, member, args) > 0
}

fn times_told(calls: &[MethodCall], member: &str, args: &str) -> usize {
    calls
        .iter()
        .filter(|c| c.member == member && c.args == args)
        .count()
}

fn ok(ui: &mut Follow, verb: &str, args: Value) -> Value {
    ui.client
        .call(verb, args)
        .unwrap()
        .unwrap_or_else(|e| panic!("{verb}: {e:?}"))
}

fn launch_id(ui: &mut Follow) -> String {
    ui.until(10, "general", |f| !row_saying(f, GENERAL, LAUNCH).is_null());
    row_saying(ui, GENERAL, LAUNCH)["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn a_message_shows_its_replies_emoji_and_links(ui: &mut Follow) {
    let launch = row_saying(ui, GENERAL, LAUNCH);
    let summary = &launch["replies"];
    assert_eq!(
        (&summary["count"], &summary["unread"]),
        (&json!(3), &json!(1))
    );
    assert_eq!(summary["following"], true);
    assert_eq!(summary["people"][0]["name"], "Alice Smith");
    assert_eq!(summary["people"].as_array().unwrap().len(), 3);
    assert!(summary["last_at"].as_i64().unwrap() > 0, "{summary}");
    let rich = launch["rich"].as_str().unwrap();
    assert!(
        rich.contains("<img src=\"file://") && rich.contains("partyparrot.png\" width=\"18\""),
        "{rich}"
    );
    let pills = launch["reaction_pills"].as_array().unwrap();
    assert_eq!(
        (&pills[0]["mine"], &pills[1]["mine"]),
        (&json!(true), &json!(true))
    );
    assert!(
        pills[0]["picture"]
            .as_str()
            .unwrap()
            .ends_with("partyparrot.png")
    );
    assert_eq!(pills[1].get("picture"), None);
    let notes = row_saying(ui, GENERAL, "See the release notes before Friday");
    assert_eq!(
        notes["rich"],
        "See the <a href=\"https://example.org/notes\">release notes</a> before Friday"
    );
    assert_eq!(notes["replies"], Value::Null);
    let moved = row_saying(ui, GENERAL, MOVED);
    assert!(
        moved["rich"]
            .as_str()
            .unwrap()
            .starts_with("Icons moved to <a href=\"mention:0\"><b>#design</b></a>, ship it <img"),
        "{}",
        moved["rich"]
    );
    let broadcast = row_saying(ui, GENERAL, "I'll take the second half then");
    assert_eq!(
        broadcast["in_chat_line"],
        format!("replied to a thread: {LAUNCH}")
    );
    let in_chat_rich = broadcast["in_chat_rich"].as_str().unwrap();
    assert!(
        in_chat_rich
            .starts_with("replied to a thread: Launch checklist is in the doc <img src=\"file://")
            && in_chat_rich.ends_with("> who takes QA?"),
        "{in_chat_rich}"
    );
}

fn the_replies_open_with_their_parent_first(ui: &mut Follow, setup: &Setup, launch: &str) {
    let (rows, head) = replies_topics(launch);
    ui.client
        .sub(&[rows.as_str(), head.as_str()])
        .unwrap()
        .unwrap();
    ui.until(10, "replies", |f| f.ids(&rows).len() >= 6);
    let shown = ui.get(&rows);
    assert_eq!(
        (&shown[0]["id"], &shown[0]["head"]),
        (&json!(launch), &json!(true))
    );
    assert_eq!(
        shown[1],
        json!({"id": "#count", "type": "count", "text": "3 replies"})
    );
    assert_eq!(shown[2]["type"], "day");
    let words: Vec<&str> = shown.as_array().unwrap()[3..]
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        words,
        [
            "I can take the first half",
            "Great, I'll do the rest",
            "1 unread reply",
            "I'll take the second half then"
        ]
    );
    ui.until(5, "the head", |f| {
        f.get(&head)["chat_name"] == "#general" && f.get(&head)["loading"] == false
    });
    let state = ui.get(&head);
    assert_eq!(
        (&state["following"], &state["count"], &state["loading"]),
        (&json!(true), &json!(3), &json!(false))
    );
    let asked = format!(r#"("C0GENERAL", "{launch}")"#);
    eventually(Duration::from_secs(5), || {
        let calls = setup.calls();
        told(&calls, "ViewingReplies", &asked) && told(&calls, "MarkRepliesRead", &asked)
    });
    assert!(told(
        &setup.calls(),
        "ListReplies",
        &format!(r#"("C0GENERAL", "{launch}", int64 0, uint32 40)"#)
    ));
}

fn a_new_reply_goes_to_the_replies_only(ui: &mut Follow, setup: &Setup, launch: &str) {
    let (rows, _) = replies_topics(launch);
    setup.demo_does("reply");
    ui.until(5, "the reply", |f| {
        !row_saying(f, &rows, "Done with my half :shipit:").is_null()
    });
    ui.until(5, "the count", |f| {
        row_saying(f, GENERAL, LAUNCH)["replies"]["count"] == 4
    });
    assert!(row_saying(ui, GENERAL, "Done with my half :shipit:").is_null());
    ui.until(5, "the head's count", |f| {
        row_saying(f, &rows, LAUNCH)["replies"]["count"] == 4
    });
    setup.demo_does("broadcast");
    ui.until(5, "also in the chat", |f| {
        !row_saying(f, GENERAL, "QA is done for everyone").is_null()
            && !row_saying(f, &rows, "QA is done for everyone").is_null()
    });
}

fn typing_shows_only_where_it_happens(ui: &mut Follow, setup: &Setup, launch: &str) {
    let (rows, _) = replies_topics(launch);
    let typing = |f: &Follow, topic: &str| f.ids(topic).last().is_some_and(|id| id == "#typing");
    for (starts, stops, here, elsewhere) in [
        ("typing", "idle", GENERAL, rows.as_str()),
        ("reply-typing", "reply-idle", rows.as_str(), GENERAL),
    ] {
        setup.demo_does(starts);
        ui.until(5, "typing", |f| typing(f, here));
        assert!(!typing(ui, elsewhere));
        setup.demo_does(stops);
        ui.until(5, "idle", |f| !typing(f, here));
    }
}

fn a_reply_is_sent_and_shows_at_once(ui: &mut Follow, setup: &Setup, launch: &str) {
    let (rows, head) = replies_topics(launch);
    let args = json!({"service": "Slack", "chat": "C0GENERAL", "parent": launch,
                      "text": "On it", "in_chat": true});
    ok(ui, "inbox.send", args);
    ui.until(5, "shown at once", |f| {
        !row_saying(f, &rows, "On it").is_null()
    });
    let placeholder = row_saying(ui, &rows, "On it");
    assert_eq!(
        (
            &placeholder["id"],
            &placeholder["parent"],
            &placeholder["in_chat"]
        ),
        (&json!("sending-1"), &json!(launch), &json!(true))
    );
    ui.until(5, "sent", |f| {
        let sent = row_saying(f, &rows, "On it");
        sent["id"] != "sending-1" && sent["ticks"] == "sent"
    });
    ui.until(5, "also in the chat", |f| {
        !row_saying(f, GENERAL, "On it").is_null()
    });
    assert!(told(
        &setup.calls(),
        "SendReply",
        &format!(r#"("C0GENERAL", "{launch}", "On it", true)"#)
    ));
    ok(
        ui,
        "inbox.follow",
        json!({"service": "Slack", "chat": "C0GENERAL", "parent": launch, "on": false}),
    );
    ui.until(5, "unfollowed", |f| f.get(&head)["following"] == false);
    let typing =
        json!({"service": "Slack", "chat": "C0GENERAL", "parent": launch, "what": "typing"});
    ok(ui, "inbox.typing", typing);
    eventually(TYPING_TAKEN_BACK, || {
        told(&setup.calls(), "Typing", r#"("C0GENERAL", "")"#)
    });
    let moved = row_saying(ui, GENERAL, MOVED)["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (other_rows, _) = replies_topics(&moved);
    ui.client.sub(&[other_rows.as_str()]).unwrap().unwrap();
    ui.until(10, "the other replies", |f| f.ids(&other_rows).len() >= 4);
    let launch_viewed = format!(r#"("C0GENERAL", "{launch}")"#);
    let viewed = times_told(&setup.calls(), "ViewingReplies", &launch_viewed);
    ui.client.unsub(&[other_rows.as_str()]).unwrap();
    eventually(Duration::from_secs(5), || {
        times_told(&setup.calls(), "ViewingReplies", &launch_viewed) > viewed
    });
    ui.client.unsub(&[rows.as_str(), head.as_str()]).unwrap();
    eventually(Duration::from_secs(5), || {
        told(&setup.calls(), "ViewingReplies", r#"("", "")"#)
    });
}

fn listed_elsewhere_rows_say_where_they_open(ui: &mut Follow, launch: &str) {
    ui.client.sub(&[THREADS, ACTIVITY]).unwrap().unwrap();
    ui.until(10, "threads and activity", |f| {
        f.ids(THREADS).len() >= 2 && f.ids(ACTIVITY).len() >= 4
    });
    let followed = row_saying(ui, THREADS, LAUNCH);
    assert_eq!(followed["origin_name"], "#general");
    assert_eq!(
        followed["opens"],
        json!({"chat": "C0GENERAL", "parent": launch, "message": launch})
    );
    let lines: Vec<(Value, Value)> = ui
        .get(ACTIVITY)
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["type"] == "msg")
        .map(|r| (r["activity_line"].clone(), r["opens"]["parent"].clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (json!("reacted ✅\u{fe0f} to yours"), json!("")),
            (json!("mentioned you"), json!("")),
            (json!("replied"), json!(launch)),
        ]
    );
    let activity = ui.get(ACTIVITY);
    let runs: Vec<&Value> = activity
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["type"] == "msg")
        .map(|r| &r["run"])
        .collect();
    assert!(runs.iter().all(|run| **run == json!(false)), "{runs:?}");
}

fn chat_ids(ui: &Follow, topic: &str) -> Vec<String> {
    ui.ids(topic)
        .into_iter()
        .filter(|id| !id.starts_with('#'))
        .collect()
}

fn busy_channels_stay_out_of_all(ui: &mut Follow) {
    ui.client.sub(&[ALL, OWN_VIEW]).unwrap().unwrap();
    ui.until(10, "both lists", |f| {
        chat_ids(f, ALL).len() >= 6 && chat_ids(f, OWN_VIEW).len() == 9
    });
    let design = ui
        .get(ALL)
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "Slack/C0DESIGN")
        .cloned()
        .unwrap();
    assert!(
        design["badge_picture"]
            .as_str()
            .unwrap()
            .ends_with("mars-fake-slack-madeup.png")
    );
    assert_eq!(
        ui.row(OWN_VIEW, "Slack/C0DESIGN").get("badge_picture"),
        None
    );
    let mut all = chat_ids(ui, ALL);
    all.sort();
    assert_eq!(
        all,
        [
            "Slack/C0DESIGN",
            "Slack/C0GENERAL",
            "Slack/D0ALICE",
            "Slack/D0FRANK",
            "Slack/G0LEADS",
            "Slack/G0MPIM"
        ]
    );
    assert_eq!(
        &chat_ids(ui, OWN_VIEW)[..2],
        ["Slack/~threads", "Slack/~activity"]
    );
    ui.client.unsub(&[ALL, OWN_VIEW]).unwrap();
}

fn a_clicked_reply_opens_its_replies(ui: &mut Follow, setup: &Setup, launch: &str) {
    ui.client.sub(&["ui"]).unwrap().unwrap();
    setup.demo_does("open-replies");
    let opened = until(
        &mut ui.client,
        Duration::from_secs(5),
        |m| matches!(m, FromCore::Ev { ev, data, .. } if ev == "ui.open" && data["args"].as_array().is_some_and(|a| a.len() == 4)),
    );
    let FromCore::Ev { data, .. } = opened else {
        unreachable!("until gave what it matched")
    };
    assert_eq!(
        *data,
        json!({"panel": "inbox", "args": ["Slack", "C0GENERAL", "replies", launch]})
    );
}

fn the_workspace_names_the_account(ui: &mut Follow) {
    ui.until(5, "the overview", |f| {
        f.get(OVERVIEW)["views"]
            .as_array()
            .is_some_and(|views| views.iter().any(|v| v["view"] == "Slack"))
    });
    let views = ui.get(OVERVIEW)["views"].clone();
    let slack = views
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["view"] == "Slack")
        .unwrap();
    assert_eq!(
        (&slack["name"], &slack["tint"], &slack["replies"]),
        (&json!("Made-up Works"), &json!("purple"), &json!(true))
    );
    assert!(
        slack["picture"]
            .as_str()
            .unwrap()
            .ends_with("mars-fake-slack-madeup.png")
    );
    assert_eq!(views[0]["replies"], false);
    let account = ui.get(ACCOUNTS)["accounts"][0].clone();
    assert_eq!(
        (&account["title"], &account["sub"]),
        (&json!("Made-up Works"), &json!("madeup.slack.com"))
    );
    let accounts = ui.get(ACCOUNTS);
    let addable: Vec<&str> = accounts["addable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["sub"].as_str().unwrap())
        .collect();
    assert_eq!(addable[3], "Add another workspace");
}

fn signing_in_picks_a_workspace(ui: &mut Follow, setup: &Setup) {
    ok(ui, "ui.shown", json!({"surfaces": ["messages"]}));
    setup.demo_does("sign-in");
    ui.until(5, "the workspaces", |f| {
        f.get(ACCOUNTS)["accounts"][0]["ask"] == "workspace"
    });
    let account = ui.get(ACCOUNTS)["accounts"][0].clone();
    let workspaces = account["workspaces"].as_array().unwrap();
    assert_eq!(
        (
            &workspaces[1]["name"],
            &workspaces[1]["domain"],
            &workspaces[1]["taken"]
        ),
        (
            &json!("Other Corp"),
            &json!("othercorp.slack.com"),
            &json!(false)
        )
    );
    assert_eq!(account["steps"].as_array().unwrap().len(), 2);
    setup.demo_does("sign-in-none");
    ok(ui, "inbox.reload", json!({"topic": ACCOUNTS}));
    ui.until(5, "sign in to the app first", |f| {
        f.get(ACCOUNTS)["accounts"][0]["ask"] == "zen"
    });
    setup.demo_does("sign-in");
    ui.until(
        ASKED_AGAIN_WITHIN,
        "asked again while none were found",
        |f| f.get(ACCOUNTS)["accounts"][0]["ask"] == "workspace",
    );
    ok(
        ui,
        "inbox.account_workspace",
        json!({"service": "Slack", "id": "T0OTHER"}),
    );
    ui.until(5, "connected", |f| {
        let account = &f.get(ACCOUNTS)["accounts"][0];
        account["word"] == "Connected" && account["title"] == "Other Corp"
    });
    assert!(told(&setup.calls(), "ChooseWorkspace", r#"("T0OTHER",)"#));
}

#[test]
fn slack_replies_listed_rows_and_the_workspace() {
    let setup = Setup::with(SLACK);
    let home = Home::new("acting");
    let core = home.core(&setup, false);
    let mut ui = Follow::new(&core, Role::Ui, &[GENERAL, OVERVIEW, ACCOUNTS]);
    let launch = launch_id(&mut ui);
    busy_channels_stay_out_of_all(&mut ui);
    a_message_shows_its_replies_emoji_and_links(&mut ui);
    the_replies_open_with_their_parent_first(&mut ui, &setup, &launch);
    a_new_reply_goes_to_the_replies_only(&mut ui, &setup, &launch);
    typing_shows_only_where_it_happens(&mut ui, &setup, &launch);
    a_reply_is_sent_and_shows_at_once(&mut ui, &setup, &launch);
    listed_elsewhere_rows_say_where_they_open(&mut ui, &launch);
    the_workspace_names_the_account(&mut ui);
    signing_in_picks_a_workspace(&mut ui, &setup);
}

#[test]
fn a_dev_core_reads_replies_and_tells_nothing() {
    let setup = Setup::with(SLACK);
    let home = Home::new("observing");
    let core = home.core(&setup, true);
    let mut ui = Follow::new(&core, Role::Ui, &[GENERAL]);
    let launch = launch_id(&mut ui);
    let (rows, head) = replies_topics(&launch);
    ui.client
        .sub(&[rows.as_str(), head.as_str()])
        .unwrap()
        .unwrap();
    ui.until(10, "replies", |f| f.ids(&rows).len() >= 6);
    let denied = ui
        .client
        .call(
            "inbox.follow",
            json!({"service": "Slack", "chat": "C0GENERAL", "parent": launch, "on": false}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(denied.code, "denied");
    std::thread::sleep(Duration::from_millis(500));
    let calls = setup.calls();
    let acting = [
        "ViewingReplies",
        "MarkRepliesRead",
        "Viewing",
        "MarkRead",
        "Follow",
    ];
    assert!(
        calls.iter().all(|c| !acting.contains(&c.member.as_str())),
        "{calls:?}"
    );
    assert!(calls.iter().any(|c| c.member == "ListReplies"));
    a_clicked_reply_opens_its_replies(&mut ui, &setup, &launch);
}
