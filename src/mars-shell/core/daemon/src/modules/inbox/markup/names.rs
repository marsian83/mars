use super::super::look;
use super::decorations::{CustomEmoji, Dressing, NamedLink};
use super::escape;

const PERSON_SIGN: char = '@';
const CHANNEL_SIGN: char = '#';
const CHANNEL_ID_STARTS: [char; 2] = ['C', 'G'];

fn is_channel_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| CHANNEL_ID_STARTS.contains(&c))
        && chars.clone().next().is_some()
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

struct Mention {
    name: String,
    index: usize,
    sign: char,
}

pub(super) struct Names {
    mentions: Vec<Mention>,
    links: Vec<NamedLink>,
    emoji: Vec<CustomEmoji>,
    starts: Vec<char>,
}

pub(super) enum Named<'a> {
    Words(&'a str),
    Mention {
        name: &'a str,
        index: usize,
        sign: char,
    },
    Link {
        words: &'a str,
        address: &'a str,
    },
    Emoji {
        picture: &'a str,
    },
}

impl Names {
    pub(super) fn new(names: &[String], dressing: &Dressing) -> Names {
        let mut mentions: Vec<Mention> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let escaped = escape(name);
            let id = dressing.mention_ids.get(index).map_or("", String::as_str);
            let sign = if is_channel_id(id) {
                CHANNEL_SIGN
            } else {
                PERSON_SIGN
            };
            let known = mentions.iter().any(|m| m.name == escaped && m.sign == sign);
            if !name.is_empty() && !known {
                mentions.push(Mention {
                    name: escaped,
                    index,
                    sign,
                });
            }
        }
        mentions.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));
        let mut links: Vec<NamedLink> = dressing
            .links
            .iter()
            .filter(|link| !link.words.is_empty())
            .map(|link| NamedLink {
                words: escape(&link.words),
                address: escape(&link.address),
            })
            .collect();
        links.sort_by_key(|link| std::cmp::Reverse(link.words.chars().count()));
        let emoji: Vec<CustomEmoji> = dressing
            .emoji
            .iter()
            .map(|e| CustomEmoji {
                name: escape(&e.name),
                picture: escape(&e.picture),
            })
            .collect();
        let mut starts: Vec<char> = mentions.iter().map(|m| m.sign).collect();
        starts.extend(links.iter().filter_map(|link| link.words.chars().next()));
        starts.extend(emoji.iter().filter_map(|e| e.name.chars().next()));
        starts.sort_unstable();
        starts.dedup();
        Names {
            mentions,
            links,
            emoji,
            starts,
        }
    }

    fn mentioned_at<'a>(&self, text: &'a str, start: usize) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let sign = rest.chars().next()?;
        let after_sign = &rest[sign.len_utf8()..];
        if sign == CHANNEL_SIGN && !starts_a_word(text, start) {
            return None;
        }
        self.mentions.iter().find_map(|m| {
            let after = after_sign
                .strip_prefix(m.name.as_str())
                .filter(|_| m.sign == sign)?;
            let ends = after.chars().next().is_none_or(|c| !look::word(c));
            let length = sign.len_utf8() + m.name.len();
            let named = Named::Mention {
                name: &after_sign[..m.name.len()],
                index: m.index,
                sign,
            };
            ends.then_some((length, named))
        })
    }

    fn linked_at<'a>(
        &'a self,
        text: &'a str,
        start: usize,
        linked: &mut [bool],
    ) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let (at, link) = self.links.iter().enumerate().find(|(at, l)| {
            !linked[*at] && rest.starts_with(&l.words) && whole_words(text, start, l.words.len())
        })?;
        linked[at] = true;
        let words = &rest[..link.words.len()];
        let address = link.address.as_str();
        Some((words.len(), Named::Link { words, address }))
    }

    fn emoji_at<'a>(&'a self, text: &'a str, start: usize) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let emoji = self
            .emoji
            .iter()
            .find(|e| rest.starts_with(&e.name) && whole_words(text, start, e.name.len()))?;
        let picture = emoji.picture.as_str();
        Some((emoji.name.len(), Named::Emoji { picture }))
    }

    fn named_at<'a>(
        &'a self,
        text: &'a str,
        start: usize,
        linked: &mut [bool],
    ) -> Option<(usize, Named<'a>)> {
        self.mentioned_at(text, start)
            .or_else(|| self.linked_at(text, start, linked))
            .or_else(|| self.emoji_at(text, start))
    }

    pub(super) fn split<'a>(&'a self, text: &'a str) -> Vec<Named<'a>> {
        let mut out = Vec::new();
        let mut linked = vec![false; self.links.len()];
        let mut words_from = 0;
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let start = at;
            at += c.len_utf8();
            if let Some(end) = kept_whole_from(text, start) {
                at = end;
                continue;
            }
            if !self.starts.contains(&c) {
                continue;
            }
            let Some((length, named)) = self.named_at(text, start, &mut linked) else {
                continue;
            };
            out.push(Named::Words(&text[words_from..start]));
            out.push(named);
            words_from = start + length;
            at = words_from;
        }
        out.push(Named::Words(&text[words_from..]));
        out
    }
}

fn kept_whole_from(text: &str, start: usize) -> Option<usize> {
    let closing = match text[start..].chars().next()? {
        '&' => ';',
        '<' => '>',
        _ => return None,
    };
    text[start..].find(closing).map(|end| start + end + 1)
}

fn starts_a_word(text: &str, start: usize) -> bool {
    text[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !look::word(c))
}

fn whole_words(text: &str, start: usize, length: usize) -> bool {
    let words = &text[start..start + length];
    let first_is_word = words.chars().next().is_some_and(look::word);
    let last_is_word = words.chars().next_back().is_some_and(look::word);
    let after = text[start + length..].chars().next();
    (!first_is_word || starts_a_word(text, start))
        && (!last_is_word || after.is_none_or(|c| !look::word(c)))
}
