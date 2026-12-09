use crate::lock::lock;
use anyhow::{Result, anyhow};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore_binary::JidExt;

use super::{LOOKUP, Wa};

pub(super) fn tokens(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    let mut before: Option<char> = None;
    while let Some(at) = rest.find('@') {
        before = rest[..at].chars().last().or(before);
        let after = &rest[at + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let alone = before.is_none_or(|c| !c.is_alphanumeric() && c != '@')
            && after[digits..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
        if (5..=20).contains(&digits) && alone {
            found.push(&after[..digits]);
        }
        before = Some('@');
        rest = after;
    }
    found
}

fn own(client: &Client) -> Vec<String> {
    [client.pn(), client.lid()]
        .into_iter()
        .flatten()
        .map(|jid| jid.user_base().to_string())
        .collect()
}

fn digits_of(jid: &str) -> &str {
    jid.split(['@', ':']).next().unwrap_or(jid)
}

pub(super) fn names_everyone(text: &str) -> bool {
    let mut rest = text;
    let mut before: Option<char> = None;
    while let Some(at) = rest.find("@all") {
        before = rest[..at].chars().last().or(before);
        let after = &rest[at + 4..];
        if before.is_none_or(|c| !c.is_alphanumeric() && c != '@')
            && after.chars().next().is_none_or(|c| !c.is_alphanumeric())
        {
            return true;
        }
        before = Some('l');
        rest = after;
    }
    false
}

pub(super) fn names_you(client: &Client, message: &wa::Message, group: bool) -> bool {
    let Some(context) = message.get_base_message().context_info() else {
        return false;
    };
    let mine = own(client);
    let is_mine = |jid: &str| mine.iter().any(|own| own == digits_of(jid));
    context.mentioned_jid.iter().any(|jid| is_mine(jid))
        || (group && context.non_jid_mentions.unwrap_or(0) > 0)
        || (group
            && context.quoted_message.is_set()
            && context.participant.as_deref().is_some_and(is_mine))
}

pub(super) async fn mark(client: &Client, chat: &Jid, message: &mut wa::Message, text: &str) {
    let wanted = tokens(text);
    let everyone = chat.is_group() && names_everyone(text);
    if wanted.is_empty() && !everyone {
        return;
    }
    let tagged: Vec<String> = if wanted.is_empty() {
        Vec::new()
    } else if chat.is_group() {
        match tokio::time::timeout(LOOKUP, client.groups().fetch_metadata(chat)).await {
            Ok(Ok(meta)) => meta
                .participants
                .iter()
                .filter(|member| wanted.contains(&member.jid.user_base()))
                .map(|member| member.jid.to_non_ad_string())
                .collect(),
            _ => Vec::new(),
        }
    } else {
        let mut ids = vec![chat.to_non_ad()];
        if chat.is_lid()
            && let Ok(Some(entry)) = client.get_lid_pn_entry(chat).await
        {
            ids.push(Jid::pn(&*entry.phone_number));
        }
        ids.iter()
            .filter(|id| wanted.contains(&id.user_base()))
            .map(ToString::to_string)
            .collect()
    };
    if tagged.is_empty() && !everyone {
        return;
    }
    if let Some(words) = message.conversation.take() {
        *message = wa::Message::text_with_context(words, wa::ContextInfo::default());
    }
    macro_rules! context {
        ($($part:ident),*) => {
            $(if let Some(part) = message.$part.as_option_mut() {
                let context = part.context_info.get_or_insert_default();
                context.mentioned_jid = tagged;
                if everyone {
                    context.non_jid_mentions = Some(1);
                }
                return;
            })*
        };
    }
    context!(
        extended_text_message,
        image_message,
        video_message,
        document_message
    );
}

pub(super) async fn group_size(wa: &Wa, chat: &str) -> Option<usize> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant};
    static SIZES: LazyLock<Mutex<HashMap<String, (usize, Instant)>>> =
        LazyLock::new(Default::default);
    if let Some((size, at)) = lock(&SIZES).get(chat)
        && at.elapsed() < Duration::from_mins(10)
    {
        return Some(*size);
    }
    let size = members(wa, chat).await.ok()?.len();
    lock(&SIZES).insert(chat.to_string(), (size, Instant::now()));
    Some(size)
}

pub(super) async fn members(wa: &Wa, chat: &str) -> Result<Vec<(String, String)>> {
    let jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    if !jid.is_group() {
        return Ok(vec![(chat.to_string(), wa.store.name_of(chat, "", true))]);
    }
    let client = wa.client()?;
    let meta = tokio::time::timeout(LOOKUP, client.groups().fetch_metadata(&jid))
        .await
        .map_err(|_| anyhow!("the group's members didn't come"))?
        .map_err(|e| anyhow!("{e}"))?;
    let mine = own(client);
    let mut found = Vec::new();
    for member in &meta.participants {
        if mine.iter().any(|own| own == member.jid.user_base()) {
            continue;
        }
        let id = member.jid.to_non_ad_string();
        if member.jid.is_lid()
            && let Some(number) = &member.phone_number
        {
            wa.store.set_alias(&number.to_non_ad_string(), &id).ok();
        }
        let named = wa.store.name_of(&wa.canon_str(client, &id).await, "", true);
        found.push((id, named));
    }
    found.sort_by_key(|(_, name)| (name.starts_with(['~', '+']), name.to_lowercase()));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_stand_alone() {
        assert_eq!(
            tokens("@15555550100 hi @123456789012345, ok"),
            ["15555550100", "123456789012345"]
        );
        assert_eq!(
            tokens("mail me at a@12345678 or @12 or x@@99999"),
            Vec::<&str>::new()
        );
        assert_eq!(tokens("@@15555550100"), Vec::<&str>::new());
        assert_eq!(tokens("(@15555550100)"), ["15555550100"]);
        assert!(names_everyone("hey @all, look") && names_everyone("@all"));
        assert!(!names_everyone("@alla @allí x@all @@all"));
    }
}
