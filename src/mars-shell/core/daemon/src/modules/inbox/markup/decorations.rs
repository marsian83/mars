use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NamedLink {
    pub words: String,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomEmoji {
    pub name: String,
    pub picture: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Dressing {
    pub links: Vec<NamedLink>,
    pub emoji: Vec<CustomEmoji>,
    pub mention_ids: Vec<String>,
}

fn pairs(m: &Map<String, Value>, key: &str) -> Vec<(String, String)> {
    let pair = |item: &Value| {
        let field = |i: usize| Some(item.get(i)?.as_str()?.to_string());
        Some((field(0)?, field(1)?))
    };
    m.get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(pair).collect())
        .unwrap_or_default()
}

impl Dressing {
    pub(crate) fn of(m: &Map<String, Value>) -> Dressing {
        let links = pairs(m, "links")
            .into_iter()
            .map(|(words, address)| NamedLink { words, address })
            .collect();
        let mention_ids = m
            .get("mention_ids")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        Dressing {
            links,
            emoji: custom_emoji(m),
            mention_ids,
        }
    }
}

pub(crate) fn custom_emoji(m: &Map<String, Value>) -> Vec<CustomEmoji> {
    pairs(m, "emoji")
        .into_iter()
        .map(|(name, picture)| CustomEmoji { name, picture })
        .collect()
}
