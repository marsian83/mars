use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lock::lock;
use crate::slack::Sl;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::slack) struct Section {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub chats: Vec<String>,
}

fn default_name(kind: &str) -> &'static str {
    match kind {
        "channels" => "Channels",
        "direct_messages" => "Direct messages",
        "stars" => "Starred",
        "recent_apps" => "Apps",
        "slack_connect" => "External connections",
        _ => "Section",
    }
}

fn read_section(listed: &Value) -> (Section, String) {
    let text = |key: &str| {
        listed
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let id = text("channel_section_id");
    let kind = text("type");
    let name = match text("name") {
        name if !name.is_empty() => name,
        _ => default_name(&kind).to_string(),
    };
    let chats = listed
        .pointer("/channel_ids_page/channel_ids")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let section = Section {
        id,
        name,
        kind,
        chats,
    };
    (section, text("next_channel_section_id"))
}

fn follow_links(by_id: &HashMap<String, (Section, String)>, order: Vec<String>) -> Vec<Section> {
    let pointed: HashSet<&String> = by_id.values().map(|(_, next)| next).collect();
    let mut at = order.iter().find(|id| !pointed.contains(id)).cloned();
    let mut sorted = Vec::new();
    let mut taken = HashSet::new();
    while let Some(id) = at.take() {
        if !taken.insert(id.clone()) {
            break;
        }
        if let Some((section, next)) = by_id.get(&id) {
            sorted.push(section.clone());
            at = (!next.is_empty()).then(|| next.clone());
        }
    }
    for id in order {
        if !taken.contains(&id)
            && let Some((section, _)) = by_id.get(&id)
        {
            sorted.push(section.clone());
        }
    }
    sorted
}

fn sections_of(answer: &Value) -> Vec<Section> {
    let listed = answer
        .get("channel_sections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut by_id: HashMap<String, (Section, String)> = HashMap::new();
    let mut order = Vec::new();
    for entry in &listed {
        let (section, next) = read_section(entry);
        order.push(section.id.clone());
        by_id.insert(section.id.clone(), (section, next));
    }
    follow_links(&by_id, order)
}

pub(super) async fn load_sections(sl: &Sl) -> Result<()> {
    let answer = sl.api()?.call("users.channelSections.list", &[]).await?;
    let found = sections_of(&answer);
    sl.store
        .set_meta("sections", &serde_json::to_string(&found)?)?;
    *lock(&sl.sections) = found;
    Ok(())
}

fn plain_sections() -> Vec<Section> {
    vec![
        Section {
            id: "channels".into(),
            name: "Channels".into(),
            kind: "channels".into(),
            chats: Vec::new(),
        },
        Section {
            id: "dms".into(),
            name: "Direct messages".into(),
            kind: "direct_messages".into(),
            chats: Vec::new(),
        },
    ]
}

fn known_sections(sl: &Sl) -> Vec<Section> {
    let mut sections = lock(&sl.sections).clone();
    if sections.is_empty() {
        sections = sl
            .store
            .meta("sections")
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
    }
    if sections.is_empty() {
        sections = plain_sections();
    }
    if let Some(at) = sections
        .iter()
        .position(|s| s.kind == "stars" && !s.chats.is_empty())
    {
        let stars = sections.remove(at);
        sections.insert(0, stars);
    }
    sections
}

fn chats_of_kinds(
    every: &[(String, String)],
    kinds: &[&str],
    named: &HashSet<String>,
) -> Vec<String> {
    every
        .iter()
        .filter(|(id, kind)| kinds.contains(&kind.as_str()) && !named.contains(id))
        .map(|(id, _)| id.clone())
        .collect()
}

pub(in crate::slack) fn folders(sl: &Sl) -> Vec<(Section, Vec<String>)> {
    let sections = known_sections(sl);
    let named: HashSet<String> = sections.iter().flat_map(|s| s.chats.clone()).collect();
    let every: Vec<(String, String)> = sl
        .store
        .chat_ids()
        .unwrap_or_default()
        .into_iter()
        .map(|id| {
            let kind = sl.store.kind(&id);
            (id, kind)
        })
        .collect();
    sections
        .into_iter()
        .filter(|s| !(s.kind == "stars" && s.chats.is_empty()))
        .map(|section| {
            let chats = match section.kind.as_str() {
                "channels" => chats_of_kinds(&every, &["channel", "private"], &named),
                "direct_messages" => chats_of_kinds(&every, &["dm", "group-dm"], &named),
                _ => section.chats.clone(),
            };
            (section, chats)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sections_follow_slacks_links_and_names() {
        let answer = json!({"channel_sections": [
            {"channel_section_id": "S3", "name": "", "type": "direct_messages", "next_channel_section_id": "", "channel_ids_page": {"channel_ids": []}},
            {"channel_section_id": "S1", "name": "Team", "type": "standard", "next_channel_section_id": "S2", "channel_ids_page": {"channel_ids": ["C1", "C2"]}},
            {"channel_section_id": "S0", "name": "", "type": "stars", "next_channel_section_id": "S1", "channel_ids_page": {"channel_ids": ["D1"]}},
            {"channel_section_id": "S2", "name": "", "type": "channels", "next_channel_section_id": "S3"},
            {"channel_section_id": "S9", "name": "Loose", "type": "standard", "next_channel_section_id": "S9"}
        ]});
        let sections = sections_of(&answer);
        let names: Vec<&str> = sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Starred", "Team", "Channels", "Direct messages", "Loose"]
        );
        assert_eq!(sections[1].chats, ["C1", "C2"]);
    }
}
