use crate::lock::lock;
use crate::slack::Sl;
use crate::slack::notes::Level;
use crate::store::ChatFacts;

pub(in crate::slack) const KINDS: [&str; 4] = ["channel", "private", "dm", "group-dm"];

pub(in crate::slack) fn apply_prefs(sl: &Sl) {
    let prefs = lock(&sl.prefs).clone();
    for chat in sl.store.chat_ids().unwrap_or_default() {
        let kind = sl.store.kind(&chat);
        if !KINDS.contains(&kind.as_str()) {
            continue;
        }
        let muted = prefs.muted(&chat);
        let loud = kind != "dm" && !muted && prefs.level(&chat, &kind) == Level::Everything;
        sl.store
            .describe_chat(
                &chat,
                kind != "dm",
                ChatFacts::muted_until(if muted { -1 } else { 0 }),
            )
            .ok();
        sl.store.set_loud(&chat, loud).ok();
    }
}
