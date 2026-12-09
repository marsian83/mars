use grammers_tl_types as tl;

use super::parse::is_word;
use crate::telegram::{Tg, sync};

const MENTION_DIGITS_MIN: usize = 5;

pub(super) async fn mention(
    tg: &Tg,
    plain: &str,
    entities: &mut Vec<tl::enums::MessageEntity>,
) -> String {
    let mut out = plain.to_string();
    for (start, end) in mention_spans(plain).into_iter().rev() {
        let id = &plain[start + 1..end];
        let Ok(peer) = sync::peer_ref(tg, id).await else {
            continue;
        };
        if sync::is_group(peer.id) {
            continue;
        }
        let name = tg.store.name_of(id, "", true);
        if name.trim().is_empty()
            || name
                .trim_start_matches('+')
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ')
        {
            continue;
        }
        let at = utf16(&out[..start]);
        let (was, now) = (utf16(&out[start..end]), utf16(&name));
        shift(entities, at, was, now);
        out.replace_range(start..end, &name);
        entities.push(
            tl::types::InputMessageEntityMentionName {
                offset: at,
                length: now,
                user_id: peer.into(),
            }
            .into(),
        );
    }
    entities.sort_by_key(|e| span(e).map_or(0, |(offset, _)| offset));
    out
}

fn mention_spans(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices('@') {
        let digits = text[start + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let end = start + 1 + digits;
        let alone = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word(c))
            && text[end..].chars().next().is_none_or(|c| !is_word(c));
        if digits >= MENTION_DIGITS_MIN && alone {
            found.push((start, end));
        }
    }
    found
}

fn utf16(text: &str) -> i32 {
    i32::try_from(text.encode_utf16().count()).unwrap_or(i32::MAX)
}

fn span(entity: &tl::enums::MessageEntity) -> Option<(i32, i32)> {
    use tl::enums::MessageEntity as E;
    match entity {
        E::Bold(e) => Some((e.offset, e.length)),
        E::Italic(e) => Some((e.offset, e.length)),
        E::Strike(e) => Some((e.offset, e.length)),
        E::Code(e) => Some((e.offset, e.length)),
        E::Pre(e) => Some((e.offset, e.length)),
        E::InputMessageEntityMentionName(e) => Some((e.offset, e.length)),
        _ => None,
    }
}

fn shift(entities: &mut [tl::enums::MessageEntity], at: i32, was: i32, now: i32) {
    use tl::enums::MessageEntity as E;
    let delta = now - was;
    for entity in entities.iter_mut() {
        let (offset, length) = match entity {
            E::Bold(e) => (&mut e.offset, &mut e.length),
            E::Italic(e) => (&mut e.offset, &mut e.length),
            E::Strike(e) => (&mut e.offset, &mut e.length),
            E::Code(e) => (&mut e.offset, &mut e.length),
            E::Pre(e) => (&mut e.offset, &mut e.length),
            E::InputMessageEntityMentionName(e) => (&mut e.offset, &mut e.length),
            _ => continue,
        };
        if *offset >= at + was {
            *offset += delta;
        } else if *offset <= at && *offset + *length >= at + was {
            *length += delta;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn a_mention_given_by_the_shell_is_found_and_the_styles_around_it_follow() {
        assert_eq!(
            mention_spans("hi @123456789, and @12 or mail@99999 @555555x"),
            vec![(3, 13)]
        );
        let (plain, mut entities) = parse("*hi @123456789* there *x*");
        let (start, end) = mention_spans(&plain)[0];
        let at = utf16(&plain[..start]);
        shift(&mut entities, at, utf16(&plain[start..end]), 4);
        assert_eq!(span(&entities[0]), Some((0, 7)));
        assert_eq!(span(&entities[1]), Some((14, 1)));
    }
}
