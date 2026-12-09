use super::names::MENTION_WORDS;

pub(in crate::slack) trait Channels {
    fn by_name(&self, name: &str) -> Option<String>;
    fn is_channel(&self, id: &str) -> bool;
}

fn slack_id(id: &str, first: &[char]) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| first.contains(&c))
        && id.len() >= 2
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

struct Writer {
    out: String,
    code: bool,
}

impl Writer {
    fn step(&mut self, rest: &str, channels: &dyn Channels) -> usize {
        if rest.starts_with("```") {
            self.code = !self.code;
            self.out.push_str("```");
            return 3;
        }
        let character = rest.chars().next().unwrap_or_default();
        match character {
            '`' => {
                self.code = !self.code;
                self.out.push('`');
                1
            }
            '&' => self.push_escaped("&amp;"),
            '<' => self.push_escaped("&lt;"),
            '>' => self.push_escaped("&gt;"),
            '@' if !self.code && self.starts_word() => 1 + self.mention(rest),
            '#' if !self.code && self.starts_word() => 1 + self.channel(rest, channels),
            _ => {
                self.out.push(character);
                character.len_utf8()
            }
        }
    }

    fn push_escaped(&mut self, escaped: &str) -> usize {
        self.out.push_str(escaped);
        1
    }

    fn starts_word(&self) -> bool {
        self.out
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    }

    fn mention(&mut self, rest: &str) -> usize {
        let word = word_after_sign(rest).trim_end_matches(['.', '-', '_']);
        let special = word.strip_prefix('!').unwrap_or(word);
        if MENTION_WORDS.contains(&special) {
            self.out.extend(["<!", special, ">"]);
        } else if special == "all" {
            self.out.push_str("<!channel>");
        } else if slack_id(word, &['U', 'W']) {
            self.out.extend(["<@", word, ">"]);
        } else if slack_id(word, &['S']) {
            self.out.extend(["<!subteam^", word, ">"]);
        } else {
            self.out.push('@');
            self.out.push_str(word);
        }
        word.len()
    }

    fn channel(&mut self, rest: &str, channels: &dyn Channels) -> usize {
        let word = word_after_sign(rest).trim_end_matches(['.', '!']);
        if slack_id(word, &['C', 'G']) && channels.is_channel(word) {
            self.out.extend(["<#", word, ">"]);
        } else if let Some(id) = (!word.is_empty()).then(|| channels.by_name(word)).flatten() {
            self.out.extend(["<#", id.as_str(), "|", word, ">"]);
        } else {
            self.out.push('#');
            self.out.push_str(word);
        }
        word.len()
    }
}

fn word_after_sign(rest: &str) -> &str {
    let len = rest[1..]
        .find(|c: char| !(c.is_alphanumeric() || c == '!' || c == '_' || c == '-' || c == '.'))
        .unwrap_or(rest.len() - 1);
    &rest[1..=len]
}

pub(in crate::slack) fn write(text: &str, channels: &dyn Channels) -> String {
    let mut writer = Writer {
        out: String::with_capacity(text.len() + 16),
        code: false,
    };
    let mut at = 0;
    while at < text.len() {
        at += writer.step(&text[at..], channels);
    }
    writer.out
}
