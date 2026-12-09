use std::sync::Mutex;

use anyhow::{Result, anyhow};
use log::warn;
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;

use crate::lock::lock;
use crate::whatsapp::Wa;

const MUTED_KEY: &str = "status_muted";

pub(crate) fn muted(wa: &Wa) -> Vec<String> {
    wa.store
        .meta(MUTED_KEY)
        .map(|kept| kept.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

static MUTING: Mutex<()> = Mutex::new(());

pub(crate) fn set_muted(wa: &Wa, ids: &[String], muted: bool) {
    let _one = lock(&MUTING);
    let mut all = self::muted(wa);
    all.retain(|one| !ids.contains(one));
    if muted {
        all.extend(ids.iter().cloned());
    }
    all.sort();
    all.dedup();
    if let Err(e) = wa.store.set_meta(MUTED_KEY, &all.join("\n")) {
        warn!("keeping the muted Status list: {e}");
    }
}

pub(crate) async fn ids_of(client: &Client, jid: &Jid) -> Vec<String> {
    let jid = jid.to_non_ad();
    let mut ids = vec![jid.to_string()];
    if let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await {
        for other in [Jid::lid(&*entry.lid), Jid::pn(&*entry.phone_number)] {
            if !ids.contains(&other.to_string()) {
                ids.push(other.to_string());
            }
        }
    }
    ids
}

pub(crate) async fn mute(wa: &Wa, sender: &str, muted: bool) -> Result<()> {
    let jid: Jid = sender
        .parse()
        .map_err(|e| anyhow!("bad id {sender}: {e}"))?;
    let client = wa.client()?;
    client
        .chat_actions()
        .set_user_status_mute(&jid, muted)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    set_muted(wa, &ids_of(client, &jid).await, muted);
    Ok(())
}
