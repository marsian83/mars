use anyhow::Result;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::{self, Sl};

pub(in crate::slack) async fn emoji(sl: &Sl) -> Result<()> {
    let answer = sl.api()?.call("emoji.list", &[]).await?;
    if let Some(listed) = answer.get("emoji").and_then(Value::as_object) {
        *lock(&sl.custom) = slack::emoji::resolve(listed);
    }
    Ok(())
}
