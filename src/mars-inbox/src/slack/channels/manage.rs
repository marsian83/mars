use std::sync::Arc;

use anyhow::{Result, bail};
use log::warn;
use serde_json::Value;

use super::join::take;
use crate::slack::Sl;
use crate::slack::api::is_code;
use crate::store::ChatFacts;

pub(super) const NAME_CHARS: usize = 80;

pub(super) fn channel_name(name: &str) -> String {
    let mut out = String::new();
    for c in name
        .trim()
        .trim_start_matches('#')
        .chars()
        .flat_map(char::to_lowercase)
    {
        let c = if c.is_whitespace() || c == '.' {
            '-'
        } else {
            c
        };
        if c.is_alphanumeric() || c == '_' || (c == '-' && !out.ends_with('-')) {
            out.push(c);
        }
    }
    out.trim_matches('-').chars().take(NAME_CHARS).collect()
}

pub(crate) async fn create(sl: &Arc<Sl>, name: &str, private: bool, about: &str) -> Result<String> {
    let name = channel_name(name);
    if name.is_empty() {
        bail!("a channel needs a name");
    }
    let api = sl.api()?;
    let made = match api
        .call(
            "conversations.create",
            &[
                ("name", &name),
                ("is_private", if private { "true" } else { "false" }),
            ],
        )
        .await
    {
        Ok(made) => made,
        Err(e) if is_code(&e, "name_taken") => bail!("there's a channel called #{name} already"),
        Err(e) if is_code(&e, "restricted_action") => {
            bail!("this workspace doesn't let you make channels")
        }
        Err(e) => return Err(e),
    };
    let id = take(sl, &made).await?;
    if !about.trim().is_empty()
        && let Err(e) = api
            .call(
                "conversations.setPurpose",
                &[("channel", &id), ("purpose", about.trim())],
            )
            .await
    {
        warn!("the purpose of the new #{name}: {e:#}");
    }
    Ok(id)
}

pub(crate) async fn describe(sl: &Arc<Sl>, chat: &str, name: &str, topic: &str) -> Result<()> {
    let api = sl.api()?;
    let info = api.call("conversations.info", &[("channel", chat)]).await?;
    let now = |path: &str| {
        info.pointer(path)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let name = channel_name(name);
    if !name.is_empty() && name != now("/channel/name") {
        let renamed = match api
            .call(
                "conversations.rename",
                &[("channel", chat), ("name", &name)],
            )
            .await
        {
            Ok(renamed) => renamed,
            Err(e) if is_code(&e, "name_taken") => {
                bail!("there's a channel called #{name} already")
            }
            Err(e) => return Err(e),
        };
        let name = renamed
            .pointer("/channel/name")
            .and_then(Value::as_str)
            .unwrap_or(&name);
        sl.store
            .describe_chat(chat, true, ChatFacts::named(Some(name)))?;
    }
    if topic.trim() != now("/channel/topic/value") {
        api.call(
            "conversations.setTopic",
            &[("channel", chat), ("topic", topic.trim())],
        )
        .await?;
    }
    sl.chat_changed(chat).await;
    Ok(())
}
