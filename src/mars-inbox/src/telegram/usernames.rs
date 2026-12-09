use crate::lock::lock;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use grammers_client::peer::Peer;
use log::warn;
use tokio::runtime::{Handle, RuntimeFlavor};

use super::{Tg, sync};
use crate::store::Chat;

const RESOLVE_FOR: Duration = Duration::from_secs(3);
const NAME_LENGTHS: RangeInclusive<usize> = 4..=32;
const HOSTS: [&str; 3] = ["t.me/", "telegram.me/", "telegram.dog/"];

fn username_in(search: &str) -> Option<&str> {
    let typed = search.trim();
    let name = if let Some(name) = typed.strip_prefix('@') {
        name
    } else {
        let link = typed
            .strip_prefix("https://")
            .or_else(|| typed.strip_prefix("http://"))
            .unwrap_or(typed);
        let link = link.strip_prefix("www.").unwrap_or(link);
        let path = HOSTS.iter().find_map(|host| link.strip_prefix(host))?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let mut parts = path.split('/').filter(|p| !p.is_empty());
        match parts.next()? {
            "s" => parts.next()?,
            name => name,
        }
    };
    let fits = NAME_LENGTHS.contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    fits.then_some(name)
}

fn known() -> &'static Mutex<HashMap<String, Option<Chat>>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, Option<Chat>>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

pub(super) fn address(tg: &Tg, search: &str) -> Option<Chat> {
    let name = username_in(search)?;
    let key = name.to_lowercase();
    let cached = lock(known()).get(&key).cloned();
    let found = if let Some(found) = cached {
        found
    } else {
        let found = resolve(tg, name)?;
        lock(known()).insert(key, found.clone());
        found
    };
    found.map(|chat| {
        tg.store
            .chat(&chat.id)
            .ok()
            .flatten()
            .filter(|held| held.ts > 0)
            .unwrap_or(chat)
    })
}

#[expect(
    clippy::option_option,
    reason = "None means the lookup could not be made, Some(None) that no one has the name"
)]
fn look_up(tg: &Tg, name: &str) -> Option<Option<Peer>> {
    let handle = Handle::try_current().ok()?;
    if handle.runtime_flavor() != RuntimeFlavor::MultiThread {
        return None;
    }
    let client = tg.client().ok()?.clone();
    let asked = tokio::task::block_in_place(|| {
        handle.block_on(async {
            tokio::time::timeout(RESOLVE_FOR, client.resolve_username(name)).await
        })
    });
    match asked {
        Ok(Ok(Some(peer))) => Some(Some(peer)),
        Ok(Ok(None)) => Some(None),
        Ok(Err(e)) if e.is("USERNAME_INVALID") || e.is("USERNAME_NOT_OCCUPIED") => Some(None),
        Ok(Err(e)) => {
            warn!("who @{name} is: {e}");
            None
        }
        Err(_) => None,
    }
}

#[expect(
    clippy::option_option,
    reason = "None means the lookup could not be made, Some(None) that no one has the name"
)]
fn resolve(tg: &Tg, name: &str) -> Option<Option<Chat>> {
    let Some(peer) = look_up(tg, name)? else {
        return Some(None);
    };
    let id = sync::chat_id(peer.id());
    if id.is_empty() {
        return Some(None);
    }
    sync::remember(tg, &peer);
    let (kind, readonly) = sync::kind_of(&peer);
    tg.store.set_kind(&id, kind, readonly).ok();
    Some(Some(Chat {
        name: peer
            .name()
            .map_or_else(|| format!("@{name}"), str::to_string),
        group: sync::is_group(peer.id()),
        about: format!("@{}", peer.username().unwrap_or(name)),
        kind: kind.to_string(),
        readonly,
        id,
        ..Chat::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::username_in;

    #[test]
    fn usernames_typed_in() {
        assert_eq!(username_in("@durov"), Some("durov"));
        assert_eq!(username_in(" @Some_Bot "), Some("Some_Bot"));
        assert_eq!(username_in("t.me/durov"), Some("durov"));
        assert_eq!(username_in("https://t.me/durov?start=1"), Some("durov"));
        assert_eq!(username_in("https://t.me/s/telegram/"), Some("telegram"));
        assert_eq!(username_in("telegram.me/durov"), Some("durov"));
        assert_eq!(username_in("durov"), None);
        assert_eq!(username_in("@abc"), None);
        assert_eq!(username_in("@1abcd"), None);
        assert_eq!(username_in("@ab cd"), None);
        assert_eq!(username_in("t.me/+AbCdEfGh"), None);
        assert_eq!(username_in("t.me/"), None);
        assert_eq!(username_in("@"), None);
    }
}
