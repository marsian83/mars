use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};

use super::super::look;
use super::super::order;
use super::super::view::Service;
use super::{ALL, CONNECTED, YOU, view_includes};

fn services_for<'a>(
    view: &str,
    services: &[&'a Service],
    hidden_in_all: &BTreeSet<String>,
) -> Vec<&'a Service> {
    services
        .iter()
        .filter(|s| s.state() == CONNECTED && view_includes(view, &s.name, hidden_in_all))
        .copied()
        .collect()
}

pub(crate) fn views(
    services: &[&Service],
    current: &str,
    hidden_in_all: &BTreeSet<String>,
) -> Vec<Option<Value>> {
    let accounts = services_for(YOU, services, hidden_in_all);
    let keys = shortcuts(services, hidden_in_all);
    let name = |view: &str| match view {
        YOU => "For you".to_string(),
        ALL => "All".to_string(),
        v => services
            .iter()
            .find(|s| s.name.to_lowercase() == v.to_lowercase())
            .map_or(v.to_string(), |s| s.shown_name(&accounts)),
    };
    let line = |view: &str, glyph: &str| {
        let n: i64 = if view == ALL {
            0
        } else {
            services_for(view, services, hidden_in_all)
                .iter()
                .map(|s| s.unread())
                .sum()
        };
        let app = look::app_of(view);
        let picture = services
            .iter()
            .find(|s| s.name == view)
            .map(|s| s.picture())
            .unwrap_or_default();
        let creates: Vec<Value> = app
            .creates
            .iter()
            .map(|create| json!({"label": create.label, "action": create.action}))
            .collect();
        Some(
            json!({"view": view, "glyph": glyph, "tint": app.tint, "name": name(view), "unread": if n != 0 { n.to_string() } else { String::new() },
                    "current": view == current, "in_all": !hidden_in_all.contains(view), "finds": app.finds, "compose": app.is_mail(),
                    "picture": picture, "replies": app.replies, "availability": app.availability, "pauses": app.pauses,
                    "creates": creates, "status_text": app.status_text, "key": keys.get(view).copied().unwrap_or_default()}),
        )
    };
    let mut out = vec![line(YOU, look::GLYPH_FOR_YOU), line(ALL, look::GLYPH_ALL)];
    if !accounts.is_empty() {
        out.push(None);
        for s in &accounts {
            out.push(line(&s.name, look::app_of(&s.name).glyph));
        }
    }
    out
}

pub(crate) fn shortcuts(
    services: &[&Service],
    hidden_in_all: &BTreeSet<String>,
) -> HashMap<String, &'static str> {
    let accounts = services_for(YOU, services, hidden_in_all);
    [YOU, ALL]
        .into_iter()
        .chain(accounts.iter().map(|s| s.name.as_str()))
        .enumerate()
        .map(|(position, view)| (view.to_string(), order::shortcut(position)))
        .collect()
}
