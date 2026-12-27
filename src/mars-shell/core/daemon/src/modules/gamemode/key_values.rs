use std::ops::Range;
use std::vec::IntoIter;

enum Token {
    Text(Range<usize>),
    Open,
    Close(usize),
}

pub(super) enum Value {
    Text(Range<usize>),
    Block(Block),
}

pub(super) struct Pair {
    pub key: Range<usize>,
    pub value: Value,
}

pub(super) struct Block {
    pub pairs: Vec<Pair>,
    pub close: usize,
    pub depth: usize,
}

pub(super) struct Edit {
    pub replaced: Range<usize>,
    pub with: String,
}

#[must_use]
pub(super) fn parse(text: &str) -> Option<Block> {
    let mut tokens = tokens(text)?.into_iter();
    block(&mut tokens, 0, text.len())
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'{' => found.push(Token::Open),
            b'}' => found.push(Token::Close(at)),
            b'"' => {
                let start = at + 1;
                at = start;
                loop {
                    match *bytes.get(at)? {
                        b'"' => break,
                        b'\\' => at += 2,
                        _ => at += 1,
                    }
                }
                found.push(Token::Text(start..at));
            }
            _ => {}
        }
        at += 1;
    }
    Some(found)
}

fn block(tokens: &mut IntoIter<Token>, depth: usize, text_end: usize) -> Option<Block> {
    let mut pairs = Vec::new();
    loop {
        let key = match tokens.next() {
            None if depth == 0 => {
                return Some(Block {
                    pairs,
                    close: text_end,
                    depth,
                });
            }
            Some(Token::Close(close)) if depth > 0 => {
                return Some(Block {
                    pairs,
                    close,
                    depth,
                });
            }
            Some(Token::Text(key)) => key,
            None | Some(Token::Open | Token::Close(_)) => return None,
        };
        let value = match tokens.next()? {
            Token::Text(value) => Value::Text(value),
            Token::Open => Value::Block(block(tokens, depth + 1, text_end)?),
            Token::Close(_) => return None,
        };
        pairs.push(Pair { key, value });
    }
}

#[must_use]
pub(super) fn tabs(depth: usize) -> String {
    "\t".repeat(depth)
}

#[must_use]
pub(super) fn line_start(text: &str, at: usize) -> usize {
    let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    if text[start..at].trim().is_empty() {
        start
    } else {
        at
    }
}

impl Pair {
    #[must_use]
    pub(super) fn is_named(&self, text: &str, name: &str) -> bool {
        text[self.key.clone()].eq_ignore_ascii_case(name)
    }
}

impl Block {
    pub(super) fn named<'block>(
        &'block self,
        text: &'block str,
        name: &'block str,
    ) -> impl Iterator<Item = &'block Value> {
        self.pairs
            .iter()
            .filter(move |pair| pair.is_named(text, name))
            .map(|pair| &pair.value)
    }

    pub(super) fn blocks_named<'block>(
        &'block self,
        text: &'block str,
        name: &'block str,
    ) -> impl Iterator<Item = &'block Block> {
        self.named(text, name).filter_map(|value| match value {
            Value::Block(block) => Some(block),
            Value::Text(_) => None,
        })
    }

    pub(super) fn texts_named<'block>(
        &'block self,
        text: &'block str,
        name: &'block str,
    ) -> impl Iterator<Item = Range<usize>> + 'block {
        self.named(text, name).filter_map(|value| match value {
            Value::Text(range) => Some(range.clone()),
            Value::Block(_) => None,
        })
    }

    #[must_use]
    pub(super) fn line_start_of_close(&self, text: &str) -> usize {
        line_start(text, self.close)
    }

    #[must_use]
    pub(super) fn into_path(self, text: &str, path: &[&str]) -> Option<Block> {
        let mut found = self;
        for name in path {
            let at = found.pairs.iter().position(|pair| {
                matches!(pair.value, Value::Block(_)) && pair.is_named(text, name)
            })?;
            let Value::Block(inner) = found.pairs.swap_remove(at).value else {
                return None;
            };
            found = inner;
        }
        Some(found)
    }
}

#[must_use]
pub(super) fn edited(text: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| edit.replaced.start);
    let mut result = String::with_capacity(text.len());
    let mut copied_to = 0;
    for edit in edits {
        result.push_str(&text[copied_to..edit.replaced.start]);
        result.push_str(&edit.with);
        copied_to = edit.replaced.end;
    }
    result.push_str(&text[copied_to..]);
    result
}
