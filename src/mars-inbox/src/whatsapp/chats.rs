use crate::clock::unix_now;
use anyhow::{Result, anyhow};
use whatsapp_rust::prelude::*;

use super::{Wa, is_group};
use crate::store::{Chat, ChatFacts, phone};

fn jid(chat: &str) -> Result<Jid> {
    chat.parse().map_err(|e| anyhow!("bad chat id {chat}: {e}"))
}

pub(super) async fn pin(wa: &Wa, chat: &str, pinned: bool) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    if pinned {
        actions.pin_chat(&to).await
    } else {
        actions.unpin_chat(&to).await
    }
    .map_err(|e| anyhow!("{e}"))?;
    wa.store
        .set_pinned(chat, is_group(chat), if pinned { unix_now() } else { 0 })?;
    wa.changed(chat).await;
    Ok(())
}

pub(super) async fn mute(wa: &Wa, chat: &str, until_secs: i64) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    let (done, muted_until_ms) = match until_secs {
        0 => (actions.unmute_chat(&to).await, 0),
        secs if secs < 0 => (actions.mute_chat(&to).await, -1),
        secs => (actions.mute_chat_until(&to, secs * 1000).await, secs * 1000),
    };
    done.map_err(|e| anyhow!("{e}"))?;
    wa.store
        .describe_chat(chat, is_group(chat), ChatFacts::muted_until(muted_until_ms))?;
    wa.changed(chat).await;
    Ok(())
}

pub(super) async fn archive(wa: &Wa, chat: &str, archived: bool) -> Result<()> {
    let actions = wa.client()?.chat_actions();
    let to = jid(chat)?;
    if archived {
        actions.archive_chat(&to, None).await
    } else {
        actions.unarchive_chat(&to, None).await
    }
    .map_err(|e| anyhow!("{e}"))?;
    wa.store
        .describe_chat(chat, is_group(chat), ChatFacts::archived(archived))?;
    if archived {
        wa.store.set_pinned(chat, is_group(chat), 0)?;
    }
    wa.changed(chat).await;
    Ok(())
}

pub(super) async fn mark_unread(wa: &Wa, chat: &str) -> Result<()> {
    wa.client()?
        .chat_actions()
        .mark_chat_as_read(&jid(chat)?, false, None)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    wa.store.set_marked(chat, is_group(chat), true)?;
    wa.changed(chat).await;
    Ok(())
}

pub(super) async fn unmark(wa: &Wa, chat: &str) {
    if wa
        .store
        .chat(chat)
        .ok()
        .flatten()
        .is_some_and(|known| known.marked)
        && let (Ok(client), Ok(to)) = (wa.client(), jid(chat))
    {
        client
            .chat_actions()
            .mark_chat_as_read(&to, true, None)
            .await
            .ok();
    }
}

pub(super) fn address(search: &str, account: Option<&str>) -> Option<Chat> {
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
        assert!(address("9876543210", Some("+15550000000")).is_none());
        assert!(address("alice", india).is_none());
        assert!(address("123", india).is_none());
    }
}
