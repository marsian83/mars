//! What is done to a chat as a whole: pinned, muted, archived, marked unread. Each goes to
//! WhatsApp as a chat setting (the phone and every other device follow it), and is kept
//! here as soon as WhatsApp has it.

use anyhow::{Result, anyhow};
use whatsapp_rust::prelude::*;

use super::{Wa, is_group, now_secs};
use crate::store::{Chat, phone};

fn jid(chat: &str) -> Result<Jid> {
    chat.parse().map_err(|e| anyhow!("bad chat id {chat}: {e}"))
}

pub async fn pin(wa: &Wa, chat: &str, pinned: bool) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    if pinned {
        actions.pin_chat(&to).await
    } else {
        actions.unpin_chat(&to).await
    }
    .map_err(|e| anyhow!("{e}"))?;
    wa.store
        .set_pinned(chat, is_group(chat), if pinned { now_secs() } else { 0 })?;
    wa.changed(chat).await;
    Ok(())
}

/// Until `until` (s), for ever (-1), or no more (0).
pub async fn mute(wa: &Wa, chat: &str, until: i64) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    let (done, kept) = match until {
        0 => (actions.unmute_chat(&to).await, 0),
        u if u < 0 => (actions.mute_chat(&to).await, -1),
        u => (actions.mute_chat_until(&to, u * 1000).await, u * 1000),
    };
    done.map_err(|e| anyhow!("{e}"))?;
    wa.store
        .describe_chat(chat, is_group(chat), None, None, Some(kept), None)?;
    wa.changed(chat).await;
    Ok(())
}

/// Archiving also unpins, as on the phone.
pub async fn archive(wa: &Wa, chat: &str, archived: bool) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    if archived {
        actions.archive_chat(&to, None).await
    } else {
        actions.unarchive_chat(&to, None).await
    }
    .map_err(|e| anyhow!("{e}"))?;
    wa.store
        .describe_chat(chat, is_group(chat), None, None, None, Some(archived))?;
    if archived {
        wa.store.set_pinned(chat, is_group(chat), 0)?;
    }
    wa.changed(chat).await;
    Ok(())
}

pub async fn mark_unread(wa: &Wa, chat: &str) -> Result<()> {
    wa.client()?
        .chat_actions()
        .mark_chat_as_read(&jid(chat)?, false, None)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    wa.store.set_marked(chat, is_group(chat), true)?;
    wa.changed(chat).await;
    Ok(())
}

/// A chat marked unread by hand is unmarked everywhere once it is read here.
pub async fn unmark(wa: &Wa, chat: &str) {
    if wa
        .store
        .chat(chat)
        .ok()
        .flatten()
        .is_some_and(|known| known.marked)
        && let (Ok(client), Ok(to)) = (wa.client(), jid(chat))
    {
        let _ = client
            .chat_actions()
            .mark_chat_as_read(&to, true, None)
            .await;
    }
}

/// A phone number typed into the search ("+91 98765 43210", "9876543210"): a chat to
/// start with it. Ten digits alone are taken as this account's own country's.
pub fn address(search: &str, account: Option<&str>) -> Option<Chat> {
    let typed = search.trim();
    if typed.is_empty()
        || !typed
            .chars()
            .all(|c| c.is_ascii_digit() || " +-()".contains(c))
    {
        return None;
    }
    let mut digits: String = typed.chars().filter(char::is_ascii_digit).collect();
    if !typed.starts_with('+') && digits.len() == 10 {
        let country = account.and_then(|account| account.strip_prefix("+91").map(|_| "91"));
        digits = format!("{}{digits}", country?);
    }
    if !(8..=15).contains(&digits.len()) {
        return None;
    }
    Some(Chat {
        id: format!("{digits}@s.whatsapp.net"),
        name: phone(&digits),
        about: "Start a chat".to_string(),
        ..Chat::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_typed_in() {
        let india = Some("+919000000001");
        assert_eq!(
            address("98765 43210", india).unwrap().id,
            "919876543210@s.whatsapp.net"
        );
        assert_eq!(
            address("+91 98765-43210", india).unwrap().name,
            "+91 98765 43210"
        );
        assert_eq!(
            address("+4915112345678", india).unwrap().id,
            "4915112345678@s.whatsapp.net"
        );
        assert!(address("9876543210", Some("+15550000000")).is_none()); // whose country?
        assert!(address("alice", india).is_none());
        assert!(address("123", india).is_none());
    }
}
