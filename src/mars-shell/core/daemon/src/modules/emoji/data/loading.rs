use super::{Emoji, Kao, words};
use crate::util::py;

#[must_use]
pub(crate) fn load_emoji(text: &str) -> Vec<Emoji> {
    let mut emoji = Vec::new();
    for (order, line) in py::splitlines(text).into_iter().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [glyph, group, subgroup, name, tags, tones] = fields[..] else {
            continue;
        };
        let name_words = words(name);
        let mut tag_words = words(tags);
        tag_words.extend(words(subgroup));
        let hay = name_words
            .iter()
            .chain(&tag_words)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        emoji.push(Emoji {
            base: glyph.into(),
            group: group.into(),
            name: name.into(),
            name_words,
            tag_words,
            hay,
            tones: py::split(tones).into_iter().map(String::from).collect(),
            order,
        });
    }
    emoji
}

#[must_use]
pub(crate) fn load_kaomoji(text: &str) -> Vec<Kao> {
    py::splitlines(text)
        .into_iter()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [text, section, tags] = fields[..] else {
                return None;
            };
            Some(Kao {
                text: text.into(),
                section: section.into(),
                name: tags.into(),
                hay: format!("{section} {tags}").to_lowercase(),
            })
        })
        .collect()
}
