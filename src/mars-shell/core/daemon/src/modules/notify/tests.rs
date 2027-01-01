use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

use super::center::{Asking, Center, CloseReason, HISTORY_MAX, Out, Post};
use super::choices::Choices;
use super::holds::Holds;
use super::night::Night;
use super::note::{
    self, CRITICAL, Call, Hint, IconWearer, Image, LOW, NORMAL, Note, NoteError, Parsed, Picture,
    Reply, Sound,
};
use super::origin::{Origin, Sender};
use super::quiet::Verdict;
use super::row::{epoch_ms, row};
use super::rules::Rules;
use super::{code, markup};
use crate::modules::theme::settings_file::NotificationsSetting;
use crate::util::desktop::{self, AppIndex, Entry};

const GOLDENS: &str = include_str!("../../../../goldens/notify.jsonl");
const GOLDEN_LANGUAGES: [&str; 5] = ["de_DE.UTF-8", "de_DE", "de.UTF-8", "de", "C"];
const DIFFERENCES_SHOWN: usize = 12;

fn image_hint(described: &Value) -> Hint {
    let width = i32::try_from(described[0].as_i64().unwrap()).unwrap();
    let height = i32::try_from(described[1].as_i64().unwrap()).unwrap();
    let alpha = described[2].as_bool().unwrap();
    let channels = if alpha { 4 } else { 3 };
    Hint::Image(Image {
        width,
        height,
        rowstride: width * channels,
        alpha,
        bits: 8,
        channels,
        data: vec![0; usize::try_from(width * channels * height).unwrap()],
    })
}

fn hints_of(described: &Value) -> HashMap<String, Hint> {
    described
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, typed)| {
            let value = &typed[1];
            let hint = match typed[0].as_str().unwrap() {
                "s" => Hint::Str(value.as_str().unwrap().into()),
                "b" => Hint::Bool(value.as_bool().unwrap()),
                "image" => image_hint(value),
                _ => Hint::Int(value.as_i64().unwrap()),
            };
            (name.clone(), hint)
        })
        .collect()
}

fn golden_apps(dir: &Path, first_line: &str) -> AppIndex {
    let desktop_files: Value = serde_json::from_str(first_line).unwrap();
    for (name, text) in desktop_files["in"].as_object().unwrap() {
        let file = dir.join("applications").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text.as_str().unwrap()).unwrap();
    }
    AppIndex::read(
        &[dir.to_path_buf()],
        &GOLDEN_LANGUAGES.map(String::from),
        &desktop::path_dirs(),
    )
}

fn call_of(described: &Value) -> Call {
    let text = |name: &str| described[name].as_str().unwrap().to_string();
    Call {
        app_name: text("app"),
        replaces_id: 0,
        app_icon: text("icon"),
        summary: text("summary"),
        body: text("body"),
        actions: described["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|action| action.as_str().unwrap().into())
            .collect(),
        hints: hints_of(&described["hints"]),
        timeout: i32::try_from(described["timeout"].as_i64().unwrap()).unwrap(),
    }
}

fn parsed_as_python_shows_it(parsed: Result<Parsed, NoteError>) -> Value {
    let Ok(Parsed { note, picture }) = parsed else {
        return json!({"error": "ValueError"});
    };
    let actions: Vec<Value> = note
        .actions_but_default
        .iter()
        .map(|(key, label)| json!([key, label]))
        .collect();
    json!({
        "app": note.app, "app_id": note.app_id, "icon": note.theme_icon,
        "summary": note.summary, "body": note.body_as_sent, "actions": actions,
        "default": note.default, "urgency": note.urgency,
        "timeout": note.timeout.map_or(0, |timeout| timeout.as_millis()),
        "transient": note.transient, "resident": note.resident, "code": note.code,
        "image": match picture {
            Picture::None => Value::Null,
            Picture::ExistingFile(path) => json!(path),
            Picture::Pixels(image) => json!(format!("data:{}x{}", image.width, image.height)),
        },
    })
}

fn golden_answer(function: &str, input: &Value, apps: &AppIndex) -> Value {
    match function {
        "parse" => parsed_as_python_shows_it(note::parse(7, call_of(input), apps, 0.0)),
        "sync" => json!(note::sync_key(&hints_of(input))),
        "code" => json!(code::one_time_code(
            input[0].as_str().unwrap(),
            input[1].as_str().unwrap()
        )),
        "markup" => json!(markup::sanitize(input.as_str().unwrap())),
        other => panic!("no golden function {other}"),
    }
}

fn has_a_number_that_touches(input: &Value) -> bool {
    let touching = Regex::new(r"[\p{L}.,:-]\d|\d[\p{L}.,:-]").unwrap();
    let text = match input {
        Value::Array(words) => format!("{} {}", words[0], words[1]),
        call => format!("{} {}", call["summary"], call["body"]),
    };
    touching.is_match(&text)
}

fn forget_the_code(function: &str, answer: &mut Value) {
    match function {
        "code" => *answer = Value::Null,
        "parse" => answer["code"] = Value::Null,
        _ => {}
    }
}

#[test]
fn a_link_in_a_body_is_kept_with_the_text_beside_it() {
    for (body, shown) in [
        (
            r#"<a href="https://x.example">x</a> Tom &amp; Jerry"#,
            r#"<a href="https://x.example">x</a> Tom &amp; Jerry"#,
        ),
        (
            "<b>New</b> <a class='x' href='HTTPS://x.example/?a=1&amp;b=2'>here</a >",
            r#"<b>New</b> <a href="HTTPS://x.example/?a=1&b=2">here</a>"#,
        ),
        (
            r#"<a href="http&#58;//x.example">x</a>"#,
            r#"<a href="http://x.example">x</a>"#,
        ),
        (
            r#"<a href="mailto:bob@x.example">Bob</a>"#,
            r#"<a href="mailto:bob@x.example">Bob</a>"#,
        ),
        (r#"<a href="https://x.example"/>later"#, "later"),
    ] {
        assert_eq!(markup::sanitize(body), shown);
    }
}

#[test]
fn a_quote_in_a_links_address_cannot_end_it_early() {
    for (body, shown) in [
        (
            r#"<a href='https://good.example/"x'>t</a>"#,
            r#"<a href="https://good.example/%22x">t</a>"#,
        ),
        (
            r#"<a href="https://good.example/'x&quot;y">t</a>"#,
            r#"<a href="https://good.example/%27x%22y">t</a>"#,
        ),
    ] {
        assert_eq!(markup::sanitize(body), shown);
    }
}

#[test]
fn a_link_that_is_not_to_the_web_or_a_mail_address_is_only_words() {
    for address in [
        "\"file:///etc/passwd\"",
        "'smb://host/share'",
        "\"SMB://host/share\"",
        "\"JavaScript:alert(1)\"",
        "\"java&#115;cript:alert(1)\"",
        "\"&#x66;ile:///etc/passwd\"",
        "\" https://x.example\"",
        "\"ht\ttps://x.example\"",
        "\"ht&#10;tps://x.example\"",
        "\"https://x.example/<br>y\"",
        "\"https&#x7f;://x.example\"",
        "\"https:x.example\"",
        "\"//host/share\"",
        "\"/etc/passwd\"",
        "\"\"",
        "https://x.example",
        "file:///etc/passwd",
    ] {
        let body = format!("<b>see</b> <a href={address}>https://bank.example</a>");
        assert_eq!(
            markup::sanitize(&body),
            "see https://bank.example",
            "{body}"
        );
    }
    for tag in ["A", "area", "b", "font"] {
        let body = format!(r#"<{tag} href="https://x.example">t</{tag}>"#);
        assert_eq!(markup::sanitize(&body), "t", "{body}");
    }
    assert_eq!(
        markup::sanitize(r#"<a HREF="https://x.example">t</a>"#),
        "t"
    );
}

#[test]
fn what_xml_hides_from_a_reader_never_reaches_the_card() {
    let link = r#"<a href="file:///etc/passwd">Click</a>"#;
    for (body, shown) in [
        (format!("<b>a</b><!-- > {link} -->"), "<b>a</b>"),
        (format!("<b>a</b><?x > {link} ?>"), "<b>a</b>"),
        ("<b>a</b><!DOCTYPE x>".to_string(), "<b>a</b>"),
        (
            format!("<b>a</b><![CDATA[{link}]]>"),
            "<b>a</b>&lt;a href=&quot;file:///etc/passwd&quot;&gt;Click&lt;/a&gt;",
        ),
        ("<p>x</p><![CDATA[ & y]]>".to_string(), "x &amp; y"),
        ("<p>x</p><!-- > y -->".to_string(), "x"),
    ] {
        assert_eq!(markup::sanitize(&body), shown, "{body}");
    }
    for body in [
        format!("<!x > {link} >"),
        format!("<!-- > {link}"),
        format!("<![CDATA[ > {link}"),
        format!("<!-- c --> & {link}"),
    ] {
        assert!(!markup::sanitize(&body).contains('<'), "{body}");
    }
}

#[test]
fn text_beside_an_unknown_tag_is_not_escaped_twice() {
    for (body, shown) in [
        ("<p>Tom &amp; Jerry</p> &lt;3", "Tom &amp; Jerry &lt;3"),
        ("<a>Tom &amp; Jerry</a>", "Tom &amp; Jerry"),
    ] {
        assert_eq!(markup::sanitize(body), shown);
    }
}

#[test]
fn the_notify_python_goldens_hold() {
    let mut lines = GOLDENS.lines();
    let dir = env::temp_dir().join(format!("mars-core-apps-{}", process::id()));
    let apps = golden_apps(&dir, lines.next().unwrap());
    let (mut count, mut wrong) = (0, Vec::new());
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let (function, input, want) = (case["fn"].as_str().unwrap(), &case["in"], &case["out"]);
        let mut got = golden_answer(function, input, &apps);
        let mut want = want.clone();
        if has_a_number_that_touches(input) {
            for answer in [&mut got, &mut want] {
                forget_the_code(function, answer);
            }
        }
        if got != want {
            wrong.push(format!("{function}({input}) = {got}\n   Python: {want}"));
        }
        count += 1;
    }
    fs::remove_dir_all(&dir).unwrap();
    assert!(count > 1900, "{count}");
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(DIFFERENCES_SHOWN)].join("\n")
    );
}

pub(super) fn note(id: u32, urgency: i64) -> Note {
    Note {
        id,
        app: "App".into(),
        app_for_others: None,
        app_id: "app".into(),
        theme_icon: String::new(),
        icon_wearer: IconWearer::NoApp,
        summary: format!("n{id}"),
        body_as_sent: String::new(),
        actions_but_default: vec![],
        default: false,
        urgency,
        timeout: note::default_timeout(urgency),
        transient: false,
        resident: false,
        picture_file: None,
        code: None,
        posted_epoch_s: 0.0,
        no_toast: false,
        reply: None,
        reply_error: None,
        sound: note::sound_by_urgency(urgency),
        flashes: true,
        answer_to: None,
        is_call: false,
        origin: Origin::App(Sender {
            key: "app".into(),
            name: "App".into(),
            icon: String::new(),
        }),
    }
}

pub(super) fn warning() -> Note {
    Note {
        origin: Origin::mars(true),
        ..note(0, CRITICAL)
    }
}

pub(super) fn center(dnd: bool) -> Center {
    let night = Night::saved(&NotificationsSetting::default());
    let rules = Rules {
        holds: Holds::new(dnd, true, night, None),
        choices: Choices::default(),
    };
    Center::new(rules, None)
}

pub(super) fn arrive(
    c: &mut Center,
    mut n: Note,
    replaces: u32,
    key: Option<&str>,
    now: Instant,
) -> (u32, Vec<Out>) {
    let id = c.ids.assign(replaces, key);
    c.ids.make_live(id);
    n.id = id;
    (id, c.notify(n, Asking::First, Verdict::NotShown, now))
}

fn toast_ids(c: &Center) -> Vec<u32> {
    c.toasts().map(|n| n.id).collect()
}

const MS: fn(u64) -> Duration = Duration::from_millis;

#[test]
fn a_toast_leaves_on_time_and_the_note_stays_in_the_center() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert_eq!(
        out,
        [Out::Flash, Out::Sound(note::sound_by_urgency(NORMAL))]
    );
    assert_eq!(c.next_deadline(), Some(t0 + MS(6000)));
    assert!(c.expire_due_toasts(t0 + MS(5999)).is_empty() && toast_ids(&c) == [id]);
    assert!(
        c.expire_due_toasts(t0 + MS(6000)).is_empty(),
        "no signal: it is still in the center"
    );
    assert!(toast_ids(&c).is_empty() && c.history_newest_first.len() == 1);
    let (low, _) = arrive(&mut c, note(0, LOW), 0, None, t0);
    assert_eq!(c.next_deadline(), Some(t0 + MS(4000)), "low: 4 s");
    c.expire_due_toasts(t0 + MS(4000));
    let (crit, _) = arrive(&mut c, note(0, CRITICAL), 0, None, t0);
    assert_eq!(c.next_deadline(), None, "critical: until dismissed");
    assert_eq!(toast_ids(&c), [crit]);
    assert_ne!(low, crit);
}

#[test]
fn a_transient_toast_is_closed_with_reason_2_when_it_leaves() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut n = note(0, NORMAL);
    n.transient = true;
    let (id, _) = arrive(&mut c, n, 0, None, t0);
    assert!(c.history_newest_first.is_empty(), "not kept");
    assert_eq!(
        c.expire_due_toasts(t0 + MS(6000)),
        [Out::Closed {
            id,
            reason: CloseReason::Dismissed
        }]
    );
    c.set_dnd(true, None, t0);
    let mut n = note(0, NORMAL);
    n.transient = true;
    let (id, out) = arrive(&mut c, n, 0, None, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id,
            reason: CloseReason::Dismissed
        }]
    );
}

#[test]
fn three_toasts_at_most_the_oldest_goes_to_the_center() {
    let t0 = Instant::now();
    let mut c = center(false);
    let ids: Vec<u32> = (0..4)
        .map(|i| arrive(&mut c, note(0, NORMAL), 0, None, t0 + MS(i)).0)
        .collect();
    assert_eq!(toast_ids(&c), [ids[3], ids[2], ids[1]], "newest on top");
    assert_eq!(c.history_newest_first.len(), 4);
}

#[test]
fn a_replacement_keeps_its_place_and_starts_its_timer_again() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (a, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    let (b, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    let (again, _) = arrive(&mut c, note(0, NORMAL), a, None, t0 + MS(5000));
    assert_eq!(again, a, "replaces_id live: same id");
    assert_eq!(toast_ids(&c), [b, a], "its place kept");
    c.expire_due_toasts(t0 + MS(6000));
    assert_eq!(
        toast_ids(&c),
        [a],
        "b went on time; a was armed again at 5 s"
    );
    c.expire_due_toasts(t0 + MS(11000));
    assert!(toast_ids(&c).is_empty());
    assert_eq!(
        c.history_newest_first
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [a, b],
        "the replaced one moved to the top"
    );
}

#[test]
fn hovering_holds_the_toasts_then_each_gets_half_its_whole_timeout() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (a, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    c.set_hovered(true, t0 + MS(5000));
    assert_eq!(c.next_deadline(), None);
    let (b, _) = arrive(&mut c, note(0, LOW), 0, None, t0 + MS(6000));
    assert_eq!(
        c.next_deadline(),
        None,
        "one arriving while held gets no timer"
    );
    c.set_hovered(false, t0 + MS(20000));
    c.expire_due_toasts(t0 + MS(21999));
    assert_eq!(toast_ids(&c), [b, a]);
    c.expire_due_toasts(t0 + MS(22000));
    assert_eq!(toast_ids(&c), [a]);
    c.expire_due_toasts(t0 + MS(23000));
    assert!(toast_ids(&c).is_empty());
    let mut n = note(0, NORMAL);
    n.timeout = Some(MS(1000));
    arrive(&mut c, n, 0, None, t0);
    c.set_hovered(true, t0);
    c.set_hovered(false, t0);
    assert_eq!(c.next_deadline(), Some(t0 + MS(1500)));
}

#[test]
fn sync_keys_replace_and_a_live_replaces_id_wins() {
    let t0 = Instant::now();
    let mut c = center(false);
    let key = "x-canonical-private-synchronous:vpn";
    let (a, _) = arrive(&mut c, note(0, NORMAL), 0, Some(key), t0);
    let (a2, _) = arrive(&mut c, note(0, NORMAL), 0, Some(key), t0);
    assert_eq!(a, a2, "same key: one notification");
    let (other, _) = arrive(&mut c, note(0, NORMAL), 0, Some("synchronous:vpn"), t0);
    assert_ne!(other, a, "same value under another hint name: no collision");
    let (b, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    let (b2, _) = arrive(&mut c, note(0, NORMAL), b, Some(key), t0);
    assert_eq!(b2, b, "a live replaces_id beats the key");
    let (c3, _) = arrive(&mut c, note(0, NORMAL), 0, Some(key), t0);
    assert_eq!(c3, b, "and the key now points at it");
    assert_eq!(
        c.close_by_app(b, t0),
        [Out::Closed {
            id: b,
            reason: CloseReason::ClosedByApp
        }]
    );
    let (fresh, _) = arrive(&mut c, note(0, NORMAL), 0, Some(key), t0);
    assert!(fresh != b && fresh != a, "a closed note's key is forgotten");
    assert!(c.close_by_app(b, t0).is_empty(), "closed once, never twice");
}

#[test]
fn ids_wrap_after_u32_max_back_to_1() {
    let mut c = center(false);
    assert_eq!(c.ids.assign(0, None), 1);
    c.ids.set_next(u32::MAX);
    assert_eq!(c.ids.assign(0, None), u32::MAX);
    assert_eq!(c.ids.assign(0, None), 1, "never 0");
}

#[test]
fn the_history_keeps_50_and_closes_the_oldest() {
    let t0 = Instant::now();
    let dnd_keeps_toasts_out_of_the_way = true;
    let mut c = center(dnd_keeps_toasts_out_of_the_way);
    let (first, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    for _ in 1..HISTORY_MAX {
        arrive(&mut c, note(0, NORMAL), 0, None, t0);
    }
    let (_, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id: first,
            reason: CloseReason::Expired
        }]
    );
    assert_eq!(c.history_newest_first.len(), HISTORY_MAX);
}

#[test]
fn the_dismiss_keys_expire_toasts_and_keep_the_notes() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (a, _) = arrive(&mut c, note(0, CRITICAL), 0, None, t0);
    let (b, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(c.dismiss_latest().is_empty(), "no NotificationClosed");
    assert_eq!(toast_ids(&c), [a]);
    assert!(c.dismiss_all().is_empty());
    assert!(toast_ids(&c).is_empty(), "the critical one too");
    assert_eq!(c.history_newest_first.len(), 2);
    assert_eq!(
        c.dismiss(b),
        [Out::Closed {
            id: b,
            reason: CloseReason::Dismissed
        }],
        "dismissing a card closes it"
    );
}

#[test]
fn a_click_sends_the_token_first_then_the_action_and_dismisses() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut n = note(0, NORMAL);
    n.default = true;
    let (id, _) = arrive(&mut c, n.clone(), 0, None, t0);
    let out = c.invoke(id, "default", Some("tok")).unwrap();
    assert_eq!(
        out,
        [
            Out::Token {
                id,
                token: "tok".into()
            },
            Out::Invoked {
                id,
                key: "default".into()
            },
            Out::Closed {
                id,
                reason: CloseReason::Dismissed
            }
        ]
    );
    n.resident = true;
    let (r, _) = arrive(&mut c, n, 0, None, t0);
    assert_eq!(
        c.invoke(r, "reply", None).unwrap(),
        [Out::Invoked {
            id: r,
            key: "reply".into()
        }],
        "resident: it stays"
    );
    assert!(toast_ids(&c).contains(&r));
    assert!(!c.invoke(r, "default", None).unwrap().is_empty());
    assert!(
        !toast_ids(&c).contains(&r),
        "resident: a click puts the toast away"
    );
    assert!(c.invoke(r, "default", None).is_some(), "and keeps the note");
    let (plain, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(c.invoke(plain, "default", None).unwrap().is_empty());
    assert!(
        !toast_ids(&c).contains(&plain),
        "no default action: the click puts the toast away"
    );
    assert_eq!(
        c.history_newest_first
            .iter()
            .filter(|n| n.id == plain)
            .count(),
        1,
        "and it stays in the center"
    );
    assert!(c.invoke(999, "default", None).is_none());
}

fn live_note(c: &mut Center) -> Note {
    let id = c.ids.assign(0, None);
    c.ids.make_live(id);
    note(id, NORMAL)
}

#[test]
fn a_note_shown_elsewhere_is_closed_as_expired_and_kept_nowhere() {
    let t0 = Instant::now();
    let mut c = center(false);
    let held = live_note(&mut c);
    let id = held.id;
    assert_eq!(
        c.notify(held, Asking::First, Verdict::ShownElsewhere, t0),
        [Out::Closed {
            id,
            reason: CloseReason::Expired
        }]
    );
    assert!(c.history_newest_first.is_empty() && toast_ids(&c).is_empty());
}

#[test]
fn a_maybe_is_held_back_300_ms_and_then_counts_as_no() {
    let t0 = Instant::now();
    let mut c = center(false);
    let held = live_note(&mut c);
    let id = held.id;
    assert!(c.notify(held, Asking::First, Verdict::Maybe, t0).is_empty());
    assert_eq!(c.next_deadline(), Some(t0 + MS(300)));
    assert!(c.due_waiting(t0 + MS(299)).is_empty());
    let mut due = c.due_waiting(t0 + MS(300));
    assert_eq!(due.len(), 1);
    c.notify(due.remove(0), Asking::Again, Verdict::Maybe, t0 + MS(300));
    assert_eq!(toast_ids(&c), [id]);
}

#[test]
fn a_note_its_app_closed_while_held_back_is_dropped() {
    let t0 = Instant::now();
    let mut c = center(false);
    let held = live_note(&mut c);
    let gone = held.id;
    c.notify(held, Asking::First, Verdict::Maybe, t0);
    c.close_by_app(gone, t0);
    let mut due = c.due_waiting(t0 + MS(300));
    assert!(
        c.notify(due.remove(0), Asking::Again, Verdict::NotShown, t0)
            .is_empty()
    );
    assert!(!toast_ids(&c).contains(&gone));
}

#[test]
fn opening_the_center_takes_the_toasts_and_closes_only_the_transient_ones() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut n = note(0, NORMAL);
    n.transient = true;
    let (kept, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    let (id, _) = arrive(&mut c, n.clone(), 0, None, t0);
    assert_eq!(
        c.set_panel_open(true),
        [Out::Closed {
            id,
            reason: CloseReason::Dismissed
        }]
    );
    assert!(toast_ids(&c).is_empty());
    assert!(c.ids.is_live(kept) && !c.ids.is_live(id));
    let (shown_id, out) = arrive(&mut c, n, 0, None, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id: shown_id,
            reason: CloseReason::Dismissed
        }],
        "while open: no toast, a transient one closes"
    );
}

pub(super) fn vpn_post(summary: &str) -> Post<'_> {
    Post {
        app: "VPN",
        summary,
        body: "",
        icon: "",
        icon_wearer: IconWearer::NoApp,
        urgency: NORMAL,
        key: Some("vpn"),
        transient: false,
        silent: false,
        flashes: true,
        no_toast: false,
        actions: &[],
        answer_to: None,
        closed_to: None,
        origin: Origin::mars(true),
    }
}

#[test]
fn post_and_notify_send_with_the_same_key_replace_each_other() {
    let t0 = Instant::now();
    let mut c = center(false);
    let posted = c.post(&vpn_post("Reconnecting"), 0.0);
    let posted_id = posted.id;
    c.notify(posted, Asking::First, Verdict::NotShown, t0);
    let (sent, _) = arrive(
        &mut c,
        note(0, NORMAL),
        0,
        Some("x-canonical-private-synchronous:vpn"),
        t0,
    );
    assert_eq!(sent, posted_id);
    let again = c.post(&vpn_post("Back"), 0.0);
    assert_eq!(again.id, posted_id);
}

#[test]
fn a_withdrawn_post_is_closed_by_its_key_once() {
    let t0 = Instant::now();
    let mut c = center(false);
    let posted = c.post(&vpn_post("Reconnecting"), 0.0);
    let posted_id = posted.id;
    c.notify(posted, Asking::First, Verdict::NotShown, t0);
    assert_eq!(
        c.withdraw("vpn", t0),
        [Out::Closed {
            id: posted_id,
            reason: CloseReason::ClosedByApp
        }]
    );
    assert!(c.toasts().next().is_none() && c.notes().next().is_none());
    assert!(
        c.withdraw("vpn", t0).is_empty(),
        "nothing left under the key"
    );
}

#[test]
fn a_modules_post_tells_it_which_action_was_taken() {
    let t0 = Instant::now();
    let mut c = center(true);
    let actions = [("pause".to_string(), "Pause".to_string())];
    let asked = Post {
        urgency: CRITICAL,
        actions: &actions,
        answer_to: Some("inbox.pause_toast"),
        ..vpn_post("Also pause?")
    };
    let posted = c.post(&asked, 0.0);
    let id = posted.id;
    c.notify(posted, Asking::First, Verdict::NotShown, t0);
    assert_eq!(c.toasts().count(), 1, "our own warnings get through");
    let out = c.invoke(id, "pause", None).unwrap();
    assert!(out.contains(&Out::Answered {
        verb: "inbox.pause_toast".into(),
        id,
        key: "pause".into()
    }));
}

#[test]
fn a_module_hears_once_how_its_post_went_away() {
    let t0 = Instant::now();
    let actions = [("snooze".to_string(), "Snooze".to_string())];
    let ring = Post {
        actions: &actions,
        closed_to: Some("launcher.ring_closed"),
        ..vpn_post("Tea")
    };
    let told = |out: &[Out]| -> Vec<Option<String>> {
        out.iter()
            .filter_map(|out| match out {
                Out::ToldClosed { answer, .. } => Some(answer.clone()),
                _ => None,
            })
            .collect()
    };
    for (leaves, answer) in [("snooze", Some("snooze".to_string())), ("", None)] {
        let mut c = center(false);
        let posted = c.post(&ring, 0.0);
        let id = posted.id;
        c.notify(posted, Asking::First, Verdict::NotShown, t0);
        let out = if leaves.is_empty() {
            c.dismiss(id)
        } else {
            c.invoke(id, leaves, None).unwrap()
        };
        assert_eq!(told(&out), [answer]);
        assert_eq!(told(&c.dismiss(id)), []);
    }
}

#[test]
fn a_posts_default_action_is_a_click_on_its_body() {
    let t0 = Instant::now();
    let mut c = center(false);
    let actions = [
        ("default".to_string(), "Open".to_string()),
        ("open".to_string(), "Open".to_string()),
    ];
    let asked = Post {
        actions: &actions,
        answer_to: Some("welcome.note"),
        ..vpn_post("Finish setting up")
    };
    let posted = c.post(&asked, 0.0);
    let id = posted.id;
    assert!(posted.default);
    assert_eq!(
        posted.actions_but_default,
        [("open".to_string(), "Open".to_string())]
    );
    c.notify(posted, Asking::First, Verdict::NotShown, t0);
    let out = c.invoke(id, "default", None).unwrap();
    assert!(out.contains(&Out::Answered {
        verb: "welcome.note".into(),
        id,
        key: "default".into()
    }));
}

#[test]
fn do_not_disturb_says_so_and_keeps_toasts_away_but_our_warnings() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (warned, _) = arrive(&mut c, warning(), 0, None, t0);
    arrive(&mut c, note(0, CRITICAL), 0, None, t0);
    let out = c.set_dnd(true, None, t0);
    assert_eq!(
        out,
        [
            Out::Save,
            Out::OsdWords(vec![
                "show".into(),
                "notifications-disabled-symbolic".into(),
                "Do Not Disturb On".into()
            ])
        ]
    );
    assert_eq!(toast_ids(&c), [warned]);
    arrive(&mut c, note(0, CRITICAL), 0, None, t0);
    let (warned_again, _) = arrive(&mut c, warning(), 0, None, t0);
    assert_eq!(toast_ids(&c), [warned_again, warned]);
    c.set_panel_open(true);
    assert_eq!(
        c.set_dnd(false, None, t0),
        [Out::Save],
        "no OSD pill while the center is open"
    );
}

#[test]
fn clearing_a_group_closes_its_notes_only() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut other = note(0, NORMAL);
    other.app_id = "other".into();
    let (a, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    let (o, _) = arrive(&mut c, other, 0, None, t0);
    assert_eq!(
        c.clear(Some("app")),
        [Out::Closed {
            id: a,
            reason: CloseReason::Dismissed
        }]
    );
    assert_eq!(
        c.history_newest_first
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [o]
    );
    assert_eq!(toast_ids(&c), [o]);
}

#[test]
fn a_one_time_code_is_copied_and_its_toast_goes() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut n = note(0, NORMAL);
    n.code = Some("123456".into());
    let (id, _) = arrive(&mut c, n, 0, None, t0);
    let out = c.copy_code(id).unwrap();
    assert_eq!(out[0], Out::CopyToClipboard("123456".into()));
    assert_eq!(
        out[1],
        Out::OsdWords(vec![
            "show".into(),
            "edit-copy-symbolic".into(),
            "Copied 123456".into()
        ])
    );
    assert!(toast_ids(&c).is_empty() && c.history_newest_first.len() == 1);
}

fn chat_note() -> Note {
    let mut n = note(0, NORMAL);
    n.default = true;
    n.actions_but_default = [
        ("inline-reply", "Reply"),
        ("copy:123456", "Copy 123456"),
        ("mark-read", "Mark as read"),
        ("mute", "Mute"),
    ]
    .map(|(key, label)| (key.to_string(), label.to_string()))
    .to_vec();
    n
}

fn reply_of(c: &Center, id: u32) -> Option<Reply> {
    c.notes().find(|n| n.id == id).and_then(|n| n.reply.clone())
}

#[test]
fn a_reply_is_signalled_and_the_note_waits_for_its_app() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, _) = arrive(&mut c, chat_note(), 0, None, t0);
    assert_eq!(
        c.reply(id, "on my way").unwrap(),
        [Out::Replied {
            id,
            text: "on my way".into()
        }],
        "no dismissal: only the app knows whether it went"
    );
    assert_eq!(
        reply_of(&c, id),
        Some(Reply::Sending {
            text: "on my way".into()
        })
    );
    assert!(c.ids.is_live(id) && toast_ids(&c) == [id]);
    assert!(c.reply(id, "again").is_none(), "one reply at a time");
}

#[test]
fn only_a_live_note_with_an_inline_reply_action_takes_a_reply() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (plain, _) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(c.reply(plain, "hi").is_none());
    assert!(c.reply(999, "hi").is_none());
}

#[test]
fn closed_by_its_app_while_sending_it_shows_sent_then_goes() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, _) = arrive(&mut c, chat_note(), 0, None, t0);
    c.reply(id, "on my way");
    assert_eq!(
        c.close_by_app(id, t0 + MS(200)),
        [Out::Closed {
            id,
            reason: CloseReason::ClosedByApp
        }]
    );
    assert_eq!(reply_of(&c, id), Some(Reply::Sent));
    assert!(!c.ids.is_live(id));
    assert!(
        c.invoke(id, "default", None).is_none(),
        "closed: no more actions"
    );
    assert_eq!(c.next_deadline(), Some(t0 + MS(1700)));
    c.take_down_sent_replies(t0 + MS(1699));
    assert!(c.notes().any(|n| n.id == id));
    c.take_down_sent_replies(t0 + MS(1700));
    assert!(
        c.notes().all(|n| n.id != id),
        "gone from the toasts and the center"
    );
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn a_replacement_with_the_error_hint_fails_the_reply_and_keeps_its_text() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, _) = arrive(&mut c, chat_note(), 0, None, t0);
    c.reply(id, "on my way");
    arrive(&mut c, chat_note(), id, None, t0);
    assert_eq!(
        reply_of(&c, id),
        Some(Reply::Sending {
            text: "on my way".into()
        }),
        "a new message meanwhile changes nothing"
    );
    let mut refused = chat_note();
    refused.reply_error = Some("Not connected".into());
    arrive(&mut c, refused, id, None, t0);
    let failed = Reply::Failed {
        text: "on my way".into(),
        error: "Not connected".into(),
    };
    assert_eq!(reply_of(&c, id), Some(failed.clone()));
    arrive(&mut c, chat_note(), id, None, t0);
    assert_eq!(
        reply_of(&c, id),
        Some(failed),
        "kept through later messages"
    );
    assert!(
        c.reply(id, "on my way").is_some(),
        "and it can be sent again"
    );
    assert!(
        c.close_by_app(id, t0).len() == 1 && reply_of(&c, id) == Some(Reply::Sent),
        "then sent"
    );
}

#[test]
fn an_error_hint_with_no_reply_sent_is_ignored() {
    let t0 = Instant::now();
    let mut c = center(false);
    let mut n = chat_note();
    n.reply_error = Some("Not connected".into());
    let (id, _) = arrive(&mut c, n, 0, None, t0);
    assert_eq!(reply_of(&c, id), None);
}

#[test]
fn the_reply_hint_and_action_are_read_from_the_call() {
    let apps = AppIndex::default();
    let call = Call {
        app_name: "Chat".into(),
        actions: ["default", "Open", "inline-reply", "Reply"]
            .map(String::from)
            .to_vec(),
        hints: HashMap::from([(
            "x-mars-reply-error".to_string(),
            Hint::Str("Not connected".into()),
        )]),
        timeout: -1,
        ..Call::default()
    };
    let parsed = note::parse(7, call, &apps, 0.0).unwrap();
    assert_eq!(parsed.note.reply_label(), Some("Reply"));
    assert_eq!(parsed.note.reply_error.as_deref(), Some("Not connected"));
}

#[test]
fn a_row_says_whether_its_icon_is_an_apps() {
    let apps = AppIndex::of(&[Entry {
        id: "chat.desktop".into(),
        name: "Chat".into(),
        icon: Some("chat-app".into()),
        ..Entry::default()
    }]);
    let icon_is_app = |app_icon: &str, image_path: &str| {
        let call = Call {
            app_name: "Chat".into(),
            app_icon: app_icon.into(),
            hints: HashMap::from([("image-path".to_string(), Hint::Str(image_path.into()))]),
            ..Call::default()
        };
        row(&note::parse(7, call, &apps, 0.0).unwrap().note)["icon_is_app"].clone()
    };
    assert_eq!(icon_is_app("", ""), json!(true));
    assert_eq!(icon_is_app("chat-app", ""), json!(true));
    assert_eq!(icon_is_app("dialog-warning", ""), json!(false));
    assert_eq!(icon_is_app("", "battery-low"), json!(false));
}

#[test]
fn a_row_shows_the_reply_apart_from_the_buttons() {
    let mut n = chat_note();
    n.id = 3;
    let shown = row(&n);
    assert_eq!(
        shown["reply"],
        json!({"label": "Reply", "state": "", "text": "", "error": ""})
    );
    assert_eq!(
        shown["actions"],
        json!([
            ["copy:123456", "Copy 123456"],
            ["mark-read", "Mark as read"]
        ]),
        "three buttons in all, Reply first"
    );
    n.reply = Some(Reply::Failed {
        text: "on my way".into(),
        error: "Not connected".into(),
    });
    assert_eq!(
        row(&n)["reply"],
        json!({"label": "Reply", "state": "failed", "text": "on my way", "error": "Not connected"})
    );
    assert_eq!(row(&note(4, NORMAL))["reply"], Value::Null);
}

fn sounds_in(out: &[Out]) -> Vec<Sound> {
    out.iter()
        .filter_map(|effect| match effect {
            Out::Sound(sound) => Some(sound.clone()),
            _ => None,
        })
        .collect()
}

fn message_sound() -> Vec<Sound> {
    vec![Sound::Event("message".into())]
}

#[test]
fn a_new_toast_sounds_once_and_its_replacements_stay_quiet() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert_eq!(sounds_in(&out), message_sound());
    let (again, out) = arrive(&mut c, note(0, NORMAL), id, None, t0 + MS(100));
    assert_eq!(again, id);
    assert!(sounds_in(&out).is_empty(), "an update by id");
    let (keyed, out) = arrive(
        &mut c,
        note(0, NORMAL),
        0,
        Some("x-dunst-stack-tag:progress"),
        t0 + MS(10_000),
    );
    assert_eq!(sounds_in(&out), message_sound());
    let (same, out) = arrive(
        &mut c,
        note(0, NORMAL),
        0,
        Some("x-dunst-stack-tag:progress"),
        t0 + MS(10_000),
    );
    assert_eq!(same, keyed);
    assert!(sounds_in(&out).is_empty(), "an update by sync key");
    c.expire_due_toasts(t0 + MS(20_000));
    let (_, out) = arrive(&mut c, note(0, NORMAL), id, None, t0 + MS(30_000));
    assert!(
        sounds_in(&out).is_empty(),
        "still live in the center: an update"
    );
}

#[test]
fn do_not_disturb_and_the_open_center_keep_all_but_our_warnings_quiet() {
    let t0 = Instant::now();
    let mut c = center(true);
    let mut transient = note(0, NORMAL);
    transient.transient = true;
    let (_, out) = arrive(&mut c, transient, 0, None, t0);
    assert!(sounds_in(&out).is_empty());
    let (_, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(sounds_in(&out).is_empty());
    let (_, out) = arrive(&mut c, note(0, CRITICAL), 0, None, t0);
    assert!(
        sounds_in(&out).is_empty(),
        "an app can't get through by being urgent"
    );
    let (_, out) = arrive(&mut c, warning(), 0, None, t0);
    assert_eq!(sounds_in(&out), [Sound::Event("dialog-warning".into())]);
    c.set_dnd(false, None, t0);
    c.set_panel_open(true);
    let (_, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(
        sounds_in(&out).is_empty(),
        "no toast while the center is open"
    );
}

fn sound_of_hints(hints: &[(&str, Hint)], urgency: i64) -> Sound {
    let mut call = Call {
        app_name: "app".into(),
        summary: "s".into(),
        ..Call::default()
    };
    for (name, hint) in hints {
        call.hints.insert((*name).to_string(), hint.clone());
    }
    call.hints.insert("urgency".into(), Hint::Int(urgency));
    let apps = AppIndex::default();
    note::parse(1, call, &apps, 0.0).unwrap().note.sound
}

#[test]
fn hints_choose_the_sound() {
    let text = |value: &str| Hint::Str(value.into());
    assert_eq!(sound_of_hints(&[], NORMAL), Sound::Event("message".into()));
    assert_eq!(
        sound_of_hints(&[], CRITICAL),
        Sound::Event("dialog-warning".into())
    );
    assert_eq!(
        sound_of_hints(&[("category", text("im.received"))], NORMAL),
        Sound::Event("message-new-instant".into())
    );
    assert_eq!(
        sound_of_hints(&[("category", text("im"))], CRITICAL),
        Sound::Event("dialog-warning".into())
    );
    assert_eq!(
        sound_of_hints(
            &[
                ("suppress-sound", Hint::Bool(true)),
                ("category", text("im"))
            ],
            NORMAL
        ),
        Sound::Silent
    );
    assert_eq!(
        sound_of_hints(&[("sound-file", text("/x/ding.oga"))], NORMAL),
        Sound::File("/x/ding.oga".into())
    );
    assert_eq!(
        sound_of_hints(&[("sound-file", text("ding.oga"))], NORMAL),
        Sound::Event("message".into()),
        "only an absolute path"
    );
    assert_eq!(
        sound_of_hints(&[("sound-name", text("complete"))], NORMAL),
        Sound::Event("complete".into())
    );
    assert_eq!(
        sound_of_hints(&[("sound-name", text("message-new-email"))], NORMAL),
        Sound::Event("message".into()),
        "a name nothing plays falls back"
    );
}

fn flashes(out: &[Out]) -> bool {
    out.contains(&Out::Flash)
}

#[test]
fn every_new_toast_flashes_also_one_that_makes_no_sound() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(flashes(&out));
    let (_, out) = arrive(&mut c, note(0, NORMAL), id, None, t0);
    assert!(!flashes(&out), "an update");
    let mut plays_its_own = note(0, NORMAL);
    plays_its_own.sound = Sound::Silent;
    let (_, out) = arrive(&mut c, plays_its_own, 0, None, t0);
    assert!(flashes(&out) && sounds_in(&out).is_empty());
    let answers_the_person = Post {
        flashes: false,
        key: None,
        ..vpn_post("Saved")
    };
    let posted = c.post(&answers_the_person, 0.0);
    assert!(!flashes(&c.notify(
        posted,
        Asking::First,
        Verdict::NotShown,
        t0
    )));
    c.set_panel_open(true);
    let (_, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(!flashes(&out), "the panel is open");
    c.set_panel_open(false);
    c.set_dnd(true, None, t0);
    let (_, out) = arrive(&mut c, note(0, NORMAL), 0, None, t0);
    assert!(!flashes(&out));
}

#[test]
fn a_post_can_be_silent() {
    let t0 = Instant::now();
    let mut c = center(false);
    let quiet = Post {
        silent: true,
        ..vpn_post("Connected")
    };
    let posted = c.post(&quiet, 0.0);
    assert!(sounds_in(&c.notify(posted, Asking::First, Verdict::NotShown, t0)).is_empty());
    let mut loud = vpn_post("Lost");
    loud.key = None;
    let posted = c.post(&loud, 0.0);
    assert_eq!(
        sounds_in(&c.notify(posted, Asking::First, Verdict::NotShown, t0)),
        message_sound()
    );
}

fn history_ids(c: &Center) -> Vec<u32> {
    c.history_newest_first.iter().map(|n| n.id).collect()
}

fn posted_at(posted_epoch_s: f64) -> Note {
    Note {
        posted_epoch_s,
        ..note(0, NORMAL)
    }
}

fn without_toast(posted_epoch_s: f64) -> Note {
    Note {
        no_toast: true,
        ..posted_at(posted_epoch_s)
    }
}

#[test]
fn a_note_without_a_toast_is_only_kept() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, out) = arrive(&mut c, without_toast(5.0), 0, None, t0);
    assert!(out.is_empty(), "no sound either: {out:?}");
    assert!(toast_ids(&c).is_empty());
    assert_eq!(history_ids(&c), [id]);
}

#[test]
fn a_note_without_a_toast_updates_one_still_up_and_leaves_its_time() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (id, _) = arrive(&mut c, posted_at(5.0), 0, None, t0);
    let mut update = without_toast(5.0);
    update.summary = "with its icon".into();
    arrive(&mut c, update.clone(), id, None, t0 + MS(3000));
    assert_eq!(
        c.toasts().map(|n| n.summary.as_str()).collect::<Vec<_>>(),
        ["with its icon"]
    );
    assert_eq!(c.next_deadline(), Some(t0 + MS(6000)));
    c.expire_due_toasts(t0 + MS(6000));
    arrive(&mut c, update, id, None, t0 + MS(7000));
    assert!(toast_ids(&c).is_empty(), "one that left never comes back");
}

#[test]
fn the_history_is_in_the_order_the_notes_were_posted() {
    let t0 = Instant::now();
    let mut c = center(false);
    let (newest, _) = arrive(&mut c, posted_at(30.0), 0, None, t0);
    let (oldest, _) = arrive(&mut c, without_toast(10.0), 0, None, t0);
    let (middle, _) = arrive(&mut c, without_toast(20.0), 0, None, t0);
    assert_eq!(history_ids(&c), [newest, middle, oldest]);
    arrive(&mut c, without_toast(10.0), oldest, None, t0);
    assert_eq!(
        history_ids(&c),
        [newest, middle, oldest],
        "an update of an old note stays in its place"
    );
}

#[test]
fn a_full_history_closes_an_old_note_that_comes_late() {
    let t0 = Instant::now();
    let mut c = center(false);
    for _ in 0..HISTORY_MAX {
        arrive(&mut c, without_toast(20.0), 0, None, t0);
    }
    let kept = history_ids(&c);
    let (late, out) = arrive(&mut c, posted_at(10.0), 0, None, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id: late,
            reason: CloseReason::Expired
        }]
    );
    assert!(toast_ids(&c).is_empty());
    assert_eq!(history_ids(&c), kept);
}

#[test]
fn a_note_has_the_time_its_sender_gives_but_never_a_later_one() {
    let posted = |hint: Option<Hint>| {
        let hints = hint.map(|hint| ("x-mars-posted-ms".to_string(), hint));
        let call = Call {
            summary: "s".into(),
            hints: hints.into_iter().collect(),
            ..Call::default()
        };
        let parsed = note::parse(1, call, &AppIndex::default(), 100.0).unwrap();
        epoch_ms(parsed.note.posted_epoch_s)
    };
    assert_eq!(posted(Some(Hint::Int(60_500))), 60_500);
    assert_eq!(posted(Some(Hint::Int(200_000))), 100_000);
    assert_eq!(posted(Some(Hint::Int(0))), 100_000);
    assert_eq!(posted(Some(Hint::Str("soon".into()))), 100_000);
    assert_eq!(posted(None), 100_000);
}

#[test]
fn a_note_without_a_toast_has_none_even_if_critical_and_a_transient_one_is_closed() {
    let t0 = Instant::now();
    let mut c = center(false);
    let critical = Note {
        no_toast: true,
        ..note(0, CRITICAL)
    };
    let (id, out) = arrive(&mut c, critical, 0, None, t0);
    assert!(out.is_empty() && toast_ids(&c).is_empty(), "{out:?}");
    let transient = Note {
        transient: true,
        ..without_toast(5.0)
    };
    let (closed, out) = arrive(&mut c, transient, 0, None, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id: closed,
            reason: CloseReason::Dismissed
        }]
    );
    assert_eq!(history_ids(&c), [id]);
}

#[test]
fn a_note_without_a_toast_is_kept_the_same_in_dnd_and_with_the_panel_open() {
    let t0 = Instant::now();
    for (dnd, panel_open) in [(true, false), (false, true), (true, true)] {
        let mut c = center(dnd);
        c.set_panel_open(panel_open);
        let (id, out) = arrive(&mut c, without_toast(5.0), 0, None, t0);
        assert!(out.is_empty() && toast_ids(&c).is_empty(), "{out:?}");
        assert_eq!(history_ids(&c), [id]);
    }
}

#[test]
fn a_held_back_note_still_toasts_with_the_update_that_asked_for_none() {
    let t0 = Instant::now();
    let mut c = center(false);
    let held = live_note(&mut c);
    let update = Note {
        no_toast: true,
        summary: "with its icon".into(),
        ..held.clone()
    };
    c.notify(held, Asking::First, Verdict::Maybe, t0);
    c.notify(update, Asking::First, Verdict::Maybe, t0 + MS(100));
    for due in c.due_waiting(t0 + MS(400)) {
        c.notify(due, Asking::Again, Verdict::Maybe, t0 + MS(400));
    }
    let shown: Vec<_> = c.toasts().map(|n| n.summary.as_str()).collect();
    assert_eq!(shown, ["with its icon"]);
}

#[test]
fn only_what_came_since_the_lock_and_is_still_there_is_counted() {
    let t0 = Instant::now();
    let mut c = center(false);
    let before = live_note(&mut c);
    c.notify(before, Asking::Again, Verdict::NotShown, t0);
    assert_eq!(c.arrived_while_locked().count(), 0);
    c.set_locked(true);
    let first = live_note(&mut c);
    let second = live_note(&mut c);
    let passing = Note {
        transient: true,
        ..live_note(&mut c)
    };
    for note in [first.clone(), first.clone(), second, passing] {
        c.notify(note, Asking::Again, Verdict::NotShown, t0);
    }
    assert_eq!(c.arrived_while_locked().count(), 2);
    c.close_by_app(first.id, t0);
    assert_eq!(c.arrived_while_locked().count(), 1);
    c.set_locked(true);
    assert_eq!(c.arrived_while_locked().count(), 1);
    c.set_locked(false);
    assert_eq!(c.arrived_while_locked().count(), 0);
}
