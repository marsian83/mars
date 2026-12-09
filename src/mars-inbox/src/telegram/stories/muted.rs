use anyhow::Result;
use grammers_tl_types as tl;
use log::warn;

use crate::telegram::{Tg, sync};

const MUTED_KEY: &str = "story_hidden";

pub(in crate::telegram) fn muted(tg: &Tg) -> Vec<String> {
    tg.store
        .meta(MUTED_KEY)
        .map(|kept| kept.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

pub(super) fn set_muted(tg: &Tg, posters: &[String]) {
    let mut all = posters.to_vec();
    all.sort();
    all.dedup();
    if let Err(e) = tg.store.set_meta(MUTED_KEY, &all.join("\n")) {
        warn!("keeping the hidden story posters: {e}");
    }
}

pub(in crate::telegram) async fn mute(tg: &Tg, poster: &str, hidden: bool) -> Result<()> {
    let peer = sync::peer_ref(tg, poster).await?;
    tg.client()?
        .invoke(&tl::functions::stories::TogglePeerStoriesHidden {
            peer: peer.into(),
            hidden,
        })
        .await?;
    let mut all = muted(tg);
    all.retain(|one| one != poster);
    if hidden {
        all.push(poster.to_string());
    }
    set_muted(tg, &all);
    Ok(())
}
