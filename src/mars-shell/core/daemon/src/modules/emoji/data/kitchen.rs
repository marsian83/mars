use std::collections::HashMap;
use std::collections::HashSet;
use std::io::BufRead;

use super::Emoji;
use super::without_variation_selectors;

struct MixesSpan {
    start: usize,
    end: usize,
}

pub(crate) struct Kitchen {
    text: String,
    mixes_by_base: HashMap<String, MixesSpan>,
}

impl Kitchen {
    #[must_use]
    pub(crate) fn parse(text: String) -> Kitchen {
        let mut mixes_by_base = HashMap::new();
        let mut line_start = 0;
        for line in text.split_inclusive('\n') {
            let body = line.strip_suffix('\n').unwrap_or(line);
            let line_end = line_start + body.len();
            let (base, mixes_start) = match body.find('\t') {
                Some(tab) => (&body[..tab], line_start + tab + 1),
                None => (body, line_end),
            };
            let span = MixesSpan {
                start: mixes_start,
                end: line_end,
            };
            mixes_by_base.insert(base.to_string(), span);
            line_start += line.len();
        }
        Kitchen {
            text,
            mixes_by_base,
        }
    }

    #[must_use]
    pub(super) fn has(&self, base: &str) -> bool {
        self.mixes_by_base.contains_key(base)
    }

    #[must_use]
    pub(super) fn mixes(&self, base: &str) -> &str {
        self.mixes_by_base
            .get(base)
            .map_or("", |span| &self.text[span.start..span.end])
    }
}

pub(crate) fn kitchen_bases(reader: impl BufRead) -> HashSet<String> {
    let mut bases = HashSet::new();
    for line in reader.split(b'\n') {
        let Ok(line) = line else { break };
        let base = line.split(|&byte| byte == b'\t').next().unwrap_or_default();
        bases.insert(String::from_utf8_lossy(base).into_owned());
    }
    bases
}

#[must_use]
pub(crate) fn mixable(kitchen_bases: Option<&HashSet<String>>, emoji: &Emoji) -> bool {
    kitchen_bases.is_none_or(|bases| bases.contains(&without_variation_selectors(&emoji.base)))
}

#[must_use]
pub(crate) fn sticker_file_name(path: &str) -> String {
    format!("{}.png", path.replace('/', "_"))
}
