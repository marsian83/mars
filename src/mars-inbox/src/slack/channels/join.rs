use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

use crate::clock::unix_now;
use crate::lock::lock;
use crate::slack::api::is_code;
use crate::slack::{Sl, sync};

pub(super) async fn take(sl: &Arc<Sl>, answer: &Value) -> Result<String> {
    let mut channel = answer
        .get("channel")
        .cloned()
        .ok_or_else(|| anyhow!("Slack didn't say which channel"))?;
    channel["is_member"] = json!(true);
    let id = sync::describe(sl, &channel).ok_or_else(|| anyhow!("Slack's channel is archived"))?;
    sync::apply_prefs(sl);
    if sl.store.chat(&id)?.is_some_and(|chat| chat.ts == 0) {
        sl.store.set_last(&id, unix_now(), "")?;
    }
    lock(&sl.browsed).at = None;
    sl.chat_changed(&id).await;
    Ok(id)
}

pub(crate) async fn join(sl: &Arc<Sl>, chat: &str) -> Result<()> {
    let answer = sl
        .api()?
        .call("conversations.join", &[("channel", chat)])
        .await?;
    let id = take(sl, &answer).await?;
    lock(&sl.warm).remove(&id);
    sl.warm(&id);
    Ok(())
}

pub(crate) async fn leave(sl: &Arc<Sl>, chat: &str) -> Result<()> {
    let method = match sl.store.kind(chat).as_str() {
        "channel" | "private" => "conversations.leave",
        "dm" | "group-dm" => "conversations.close",
        _ => bail!("this isn't a chat to leave"),
    };
    match sl.api()?.call(method, &[("channel", chat)]).await {
        Ok(_) => {}
        Err(e) if is_code(&e, "last_member") => {
            bail!("you're the last one in it; archive it in Slack instead")
        }
        Err(e) if is_code(&e, "cant_leave_general") => {
            bail!("nobody can leave the workspace's general channel")
        }
        Err(e) => return Err(e),
    }
    left(sl, chat).await
}

pub(crate) async fn left(sl: &Sl, chat: &str) -> Result<()> {
    sl.store.delete_chat(chat)?;
    lock(&sl.browsed).at = None;
    sl.notes.forget(chat).await;
    sl.chat_changed(chat).await;
    if let Some(bus) = sl.bus.get() {
        bus.history("").await;
    }
    Ok(())
}
