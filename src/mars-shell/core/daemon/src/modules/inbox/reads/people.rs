use serde_json::{Value, json};

use super::PEOPLE_MOST;

fn quoted_name(name: &str) -> String {
    if !name.contains([',', ';', ':', '<', '>', '@', '(', ')', '[', ']', '\\', '"']) {
        return name.to_string();
    }
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

pub(super) fn people_rows(answer: &Value) -> Value {
    let people = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|person| {
            let name = person.get(0)?.as_str()?;
            let address = person.get(1)?.as_str()?;
            let line = if name.is_empty() || name == address {
                address.to_string()
            } else {
                format!("{} <{address}>", quoted_name(name))
            };
            Some(json!({"name": name, "address": address, "line": line}))
        })
        .take(PEOPLE_MOST as usize);
    Value::Array(people.collect())
}
