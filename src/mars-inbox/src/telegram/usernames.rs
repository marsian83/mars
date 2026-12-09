//! Starting a chat by a public username: "@name", or a link to it ("t.me/name"), typed in the
//! search. Telegram is asked who it is (a person, a bot, a channel or a group); the answer is
//! kept, and its peer remembered (so the session holds its access hash, and sending works).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use log::warn;
use tokio::runtime::{Handle, RuntimeFlavor};

use super::{Tg, sync};
use crate::store::Chat;

/// How long the search waits for Telegram to say who a name is.
const RESOLVE_FOR: Duration = Duration::from_secs(3);

/// The username a search names, if it names one: "@name", "t.me/name", "https://t.me/s/name".
/// Telegram's usernames are 4 to 32 letters, digits and underscores, starting with a letter.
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
        let path = ["t.me/", "telegram.me/", "telegram.dog/"]
            .iter()
            .find_map(|host| link.strip_prefix(host))?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let mut parts = path.split('/').filter(|p| !p.is_empty());
        match parts.next()? {
            // (a channel's page on the web)
            "s" => parts.next()?,
            name => name,
        }
    };
    let fits = (4..=32).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    fits.then_some(name)
}

/// What each name asked about turned out to be (None: no one).
fn known() -> &'static Mutex<HashMap<String, Option<Chat>>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, Option<Chat>>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

/// The chat a username search names. Called from the bus as it lists chats (not async): it
/// waits a moment on Telegram the first time a name is asked, never again.
pub fn address(tg: &Tg, search: &str) -> Option<Chat> {
    let name = username_in(search)?;
    let key = name.to_lowercase();
    let cached = known().lock().unwrap().get(&key).cloned();
    let found = match cached {
        Some(found) => found,
        None => {
            let found = resolve(tg, name)?;
            known().lock().unwrap().insert(key, found.clone());
            found
        }
    };
    // (a chat held already, as the store has it now)
    found.map(|chat| {
        tg.store
            .chat(&chat.id)
            .ok()
            .flatten()
            .filter(|held| held.ts > 0)
            .unwrap_or(chat)
    })
}

/// Asks Telegram who `name` is. None when it couldn't say (not connected, too slow): asked
/// again next time; Some(None) when no one has that name.
fn resolve(tg: &Tg, name: &str) -> Option<Option<Chat>> {
    let handle = Handle::try_current().ok()?;
    // (waiting here holds a worker thread, which only the multi-threaded runtime allows)
    if handle.runtime_flavor() != RuntimeFlavor::MultiThread {
        return None;
    }
    let client = tg.client().ok()?.clone();
    let asked = tokio::task::block_in_place(|| {
        handle.block_on(async {
            tokio::time::timeout(RESOLVE_FOR, client.resolve_username(name)).await
        })
    });
    let peer = match asked {
        Ok(Ok(Some(peer))) => peer,
        Ok(Ok(None)) => return Some(None),
        Ok(Err(e)) if e.is("USERNAME_INVALID") || e.is("USERNAME_NOT_OCCUPIED") => {
            return Some(None);
        }
        Ok(Err(e)) => {
            warn!("who @{name} is: {e}");
            return None;
        }
        Err(_) => return None,
    };
    let id = sync::chat_id(peer.id());
    if id.is_empty() {
        return Some(None);
    }
    sync::remember(tg, &peer);
    let (kind, readonly) = sync::kind_of(&peer);
    let _ = tg.store.set_kind(&id, kind, readonly);
    let chat = Chat {
        name: peer
            .name()
            .map_or_else(|| format!("@{name}"), str::to_string),
        group: sync::is_group(peer.id()),
        about: format!("@{}", peer.username().unwrap_or(name)),
        kind: kind.to_string(),
        readonly,
        id,
        ..Chat::default()
    };
    Some(Some(chat))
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
        assert_eq!(username_in("durov"), None); // (a name typed plainly is a search of the chats)
        assert_eq!(username_in("@abc"), None);
        assert_eq!(username_in("@1abcd"), None);
        assert_eq!(username_in("@ab cd"), None);
        assert_eq!(username_in("t.me/+AbCdEfGh"), None); // (an invite link)
        assert_eq!(username_in("t.me/"), None);
        assert_eq!(username_in("@"), None);
    }
}
