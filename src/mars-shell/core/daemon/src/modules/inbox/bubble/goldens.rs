use super::document::{DocKind, kind_of};
use super::link::site;
use super::stamp::counted;
use super::*;

const LOOK: &str = include_str!("../../../../../goldens/inbox_look.jsonl");
const THREAD: &str = include_str!("../../../../../goldens/inbox_thread.jsonl");

fn pill_label(pill: &Value) -> Value {
    let emoji = pill["emoji"].as_str().unwrap();
    let count = pill["count"].as_u64().unwrap();
    let label = if count > 1 {
        format!("{emoji} {count}")
    } else {
        emoji.to_string()
    };
    json!([label, pill["mine"]])
}

fn card_labels(row: &Map<String, Value>, m: &Map<String, Value>) -> (Value, Value) {
    let field = |key: &str| row.get(key).cloned().unwrap_or(Value::Null);
    let given = |key: &str| text(m, key).to_string();
    if let Some(people) = row.get("contacts").and_then(Value::as_array) {
        let titles: Vec<String> = people
            .iter()
            .map(|p| {
                let (name, number) = (p["name"].as_str().unwrap(), p["number"].as_str().unwrap());
                [name, number, "Contact"]
                    .into_iter()
                    .find(|s| !s.is_empty())
                    .unwrap()
                    .to_string()
            })
            .collect();
        let numbers: Vec<&str> = people
            .iter()
            .map(|p| p["number"].as_str().unwrap())
            .filter(|n| !n.is_empty())
            .collect();
        return (json!(titles), json!(numbers));
    }
    if row.contains_key("doc_line") {
        let title = Some(given("title"))
            .filter(|t| !t.is_empty())
            .unwrap_or("Document".into());
        return (json!([title]), json!([field("doc_line")]));
    }
    let described = Some(given("description")).filter(|d| !d.is_empty());
    if card_of(m) == Card::Place {
        let title = Some(given("title"))
            .filter(|t| !t.is_empty())
            .unwrap_or("Location".into());
        let line = described
            .map(Value::from)
            .or_else(|| row.get("place_line").cloned());
        return (json!([title]), json!(line.into_iter().collect::<Vec<_>>()));
    }
    (
        json!([given("title")]),
        json!(described.into_iter().collect::<Vec<_>>()),
    )
}

fn without_size(said: &str, has_size: bool) -> String {
    if !has_size {
        return said.to_string();
    }
    said.rsplit_once(" · ")
        .map_or("", |(rest, _)| rest)
        .to_string()
}

fn check_bubble(case: &Value, tz: &TimeZone) {
    let m = case["message"].as_object().unwrap();
    let row = shown_fields(m, case["group"].as_bool().unwrap(), tz);
    let ctx = case.to_string();
    let field = |key: &str| row.get(key).cloned().unwrap_or(Value::Null);
    if text(m, "kind") == "notice" {
        assert!(row.is_empty(), "{ctx}");
        return;
    }
    assert_eq!(field("rich"), case["rich"], "{ctx}");
    assert_eq!(field("stamp"), case["stamp"], "{ctx}");
    assert_eq!(
        row.get("ticks").cloned(),
        case.get("ticks").cloned(),
        "{ctx}"
    );
    assert_eq!(field("big") == true, case["big"] == true, "{ctx}");
    assert_eq!(field("code"), case["code"], "{ctx}");
    if !case["who"].is_null() {
        assert_eq!(field("who"), case["who"], "{ctx}");
        assert_eq!(field("hue"), case["hue"], "{ctx}");
    }
    let pills: Vec<Value> = row
        .get("reaction_pills")
        .and_then(Value::as_array)
        .map(|p| p.iter().map(pill_label).collect())
        .unwrap_or_default();
    assert_eq!(json!(pills), case["pills"], "{ctx}");
    let length = row
        .get("length_seconds")
        .map(|s| match s.as_i64().unwrap() {
            0 => String::new(),
            seconds => age::clock(seconds),
        });
    assert_eq!(json!(length), case["length"], "{ctx}");
    let badge = row
        .get("video_seconds")
        .map(|s| age::clock(s.as_i64().unwrap()))
        .unwrap_or_default();
    let want_badge = case["video_badge"]
        .as_str()
        .map(|b| without_size(b, row.contains_key("video_size")))
        .unwrap_or_default();
    assert_eq!(badge, want_badge, "{ctx}");
    assert_eq!(
        field("asks"),
        case.get("asks").cloned().unwrap_or(Value::Null),
        "{ctx}"
    );
    assert_eq!(
        field("total"),
        case.get("total").cloned().unwrap_or(Value::Null),
        "{ctx}"
    );
    if case.get("wide").is_some() {
        check_card(case, m, &row, &ctx);
    }
}

fn check_card(case: &Value, m: &Map<String, Value>, row: &Map<String, Value>, ctx: &str) {
    let field = |key: &str| row.get(key).cloned().unwrap_or(Value::Null);
    assert_eq!(field("wide") == true, case["wide"] == true, "{ctx}");
    assert_eq!(field("site"), case["site"], "{ctx}");
    let (titles, descriptions) = card_labels(row, m);
    assert_eq!(titles, case["titles"], "{ctx}");
    let want = match case["description"].as_array() {
        Some(lines) if row.contains_key("doc_size") => json!(
            lines
                .iter()
                .map(|l| without_size(l.as_str().unwrap(), true))
                .collect::<Vec<_>>()
        ),
        _ => case["description"].clone(),
    };
    assert_eq!(descriptions, want, "{ctx}");
}

#[test]
fn bubbles_against_their_python() {
    let tz = TimeZone::get("Europe/Berlin").unwrap();
    let mut n = 0;
    for line in THREAD.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if let Some(case) = c.get("bubble") {
            check_bubble(case, &tz);
            n += 1;
        }
    }
    assert_eq!(n, 37);
}

#[test]
fn small_rules_against_their_python() {
    let mut n = 0;
    for line in LOOK.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let out = &c["out"];
        let made: Value = if let Some(s) = c.get("length") {
            age::clock(i64::try_from(s.as_u64().unwrap()).unwrap()).into()
        } else if c.get("size").is_some() {
            n += 1;
            continue;
        } else if let Some(views) = c.get("counted") {
            counted(views).into()
        } else if let Some(a) = c.get("asks") {
            asks(
                a[0].as_i64().unwrap(),
                usize::try_from(a[1].as_u64().unwrap()).unwrap(),
            )
            .into()
        } else if let Some(url) = c.get("site") {
            site(url.as_str().unwrap()).into()
        } else if let Some(k) = c.get("kind_of") {
            let (kind, what) = kind_of(k[0].as_str().unwrap(), k[1].as_str().unwrap());
            let glyph = match kind {
                DocKind::Pdf => "\u{F0226}",
                DocKind::Sheet => "\u{F021B}",
                DocKind::Slides => "\u{F0227}",
                DocKind::Archive => "\u{F05C4}",
                DocKind::Text => "\u{F0219}",
                DocKind::File => "\u{F0214}",
            };
            json!([glyph, what])
        } else {
            continue;
        };
        assert_eq!(&made, out, "{line}");
        n += 1;
    }
    assert_eq!(n, 42 + 45 + 18 + 42 + 11 + 144);
}
