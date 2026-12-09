use serde_json::json;

use super::super::view::Service;
use super::*;

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_chats.jsonl");

fn chats(v: &Value) -> Vec<Chat> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_object().unwrap().clone())
        .collect()
}

fn shown_of(v: &Value) -> Shown {
    let a = v.as_array().unwrap();
    if a.first().is_some_and(Value::is_array) {
        Shown::Sections(
            a.iter()
                .map(|p| (p[0].as_str().unwrap().to_string(), chats(&p[1])))
                .collect(),
        )
    } else {
        Shown::Flat(chats(v))
    }
}

fn order(l: &ChatList) -> Value {
    Value::Array(
        l.items()
            .iter()
            .map(|i| match i {
                Item::Heading(h) => json!(["heading", h]),
                Item::Chat(k) => json!([k.service, k.chat]),
            })
            .collect(),
    )
}

fn keys(s: &Shown) -> Value {
    let flat = |c: &[Chat]| {
        Value::Array(
            c.iter()
                .map(|c| json!([text(c, "service"), text(c, "id")]))
                .collect(),
        )
    };
    match s {
        Shown::Flat(c) => flat(c),
        Shown::Sections(p) => Value::Array(p.iter().map(|(h, c)| json!([h, flat(c)])).collect()),
    }
}

fn services(v: &Value) -> Vec<Service> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let mut props = Map::new();
            props.insert("State".into(), s["state"].clone());
            props.insert("Unread".into(), s["unread"].clone());
            props.insert("Account".into(), s["account"].clone());
            Service {
                name: s["name"].as_str().unwrap().into(),
                bus: String::new(),
                props,
            }
        })
        .collect()
}

fn check_list(c: &Value, line: &str) {
    let mut l = if c["mode"] == "peek" {
        ChatList::newest_first(7)
    } else {
        ChatList::pinned_first()
    };
    l.show(shown_of(&c["show"]));
    if !c["first"].is_null() {
        assert_eq!(order(&l), c["first"], "{line}");
    }
    for step in c["steps"].as_array().unwrap() {
        if step["op"] == "drop" {
            l.drop_service(step["service"].as_str().unwrap());
        } else {
            let ret = l.update(step["chat"].as_object().unwrap().clone());
            assert_eq!(json!(ret), step["ret"], "{step}");
        }
        assert_eq!(order(&l), step["order"], "{step}\n{line}");
        let made: Vec<Value> = l
            .made_order()
            .iter()
            .map(|k| json!([k.service, k.chat]))
            .collect();
        assert_eq!(Value::Array(made), step["dict"], "{step}");
    }
    for (k, row) in c["rows"].as_object().unwrap() {
        let (service, chat) = k.split_once('/').unwrap();
        let key = ChatKey::of_chat(service, chat);
        assert_eq!(
            l.chat(&key).map(|c| Value::Object(c.clone())).as_ref(),
            Some(row)
        );
    }
}

fn check_window(c: &Value, line: &str) {
    let mut gathered = Vec::new();
    let mut full = false;
    let limit = usize::try_from(c["limit"].as_u64().unwrap()).unwrap();
    for a in c["answers"].as_array().unwrap() {
        let rows = a[1].as_array().unwrap();
        gathered.extend(
            rows.iter()
                .filter_map(|r| tagged(r, a[0].as_str().unwrap())),
        );
        full = full || rows.len() >= limit;
    }
    let w = window(
        c["view"].as_str().unwrap(),
        c["query"].as_str().unwrap(),
        c["archived"].as_bool().unwrap(),
        &gathered,
    );
    assert_eq!(keys(&w.shown), c["shown"], "{line}");
    assert_eq!(json!(w.badges), c["badges"]);
    assert_eq!(
        json!([w.vacancy.text, w.vacancy.shown]),
        c["vacancy"],
        "{line}"
    );
    assert_eq!(json!(full), c["more"]);
}

fn check_peek(c: &Value, line: &str) {
    let svcs = services(&c["services"]);
    let mut refs: Vec<&Service> = svcs.iter().collect();
    refs.sort_by(|a, b| a.name.cmp(&b.name));
    let mut l = ChatList::newest_first(7);
    let sorted = peek_sort(&chats(&c["gathered"]));
    l.show(Shown::Flat(sorted.clone()));
    assert_eq!(keys(&Shown::Flat(sorted)), c["shown"], "{line}");
    let empty = if l.items().is_empty() {
        Some(why_empty(&refs))
    } else {
        None
    };
    assert_eq!(json!(empty), c["empty"], "{line}");
}

fn check_switcher(c: &Value, line: &str) {
    let svcs = services(&c["services"]);
    let mut refs: Vec<&Service> = svcs.iter().collect();
    refs.sort_by(|a, b| a.name.cmp(&b.name));
    let got: Vec<Value> = views(&refs, c["view"].as_str().unwrap(), &BTreeSet::new())
        .into_iter()
        .map(|l| {
            l.map_or(Value::Null, |l| {
                json!([l["glyph"], l["name"], l["unread"], l["current"]])
            })
        })
        .collect();
    assert_eq!(Value::Array(got), c["choices"], "{line}");
}

#[test]
fn lists_window_peek_and_switcher_against_their_python() {
    let mut n: HashMap<&str, usize> = HashMap::new();
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let kind = match c["kind"].as_str().unwrap() {
            "list" => "list",
            "window" => "window",
            "peek" => "peek",
            _ => "switcher",
        };
        *n.entry(kind).or_default() += 1;
        match kind {
            "list" => check_list(&c, line),
            "window" => check_window(&c, line),
            "peek" => check_peek(&c, line),
            _ => check_switcher(&c, line),
        }
    }
    assert_eq!(
        (n["list"], n["window"], n["peek"], n["switcher"]),
        (34, 19, 12, 8)
    );
}
