//! Polls: what one asks, and who chose what. A vote travels encrypted with the poll's own
//! secret, which comes inside the poll (kept with it, as it came); ours goes the same way.
//! Each voter's latest choice is the one that counts.

use anyhow::{Result, anyhow};
use log::warn;
use whatsapp_rust::PollVoteCiphertext;
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::{Wa, is_group, media, now_secs};
use crate::store::{Message, Shown, hex, status};

type Creation = wa::message::PollCreationMessage;

/// The poll a message asks, whichever of WhatsApp's versions it came as.
pub fn creation(message: &wa::Message) -> Option<&Creation> {
    let base = message.get_base_message();
    for poll in [
        &base.poll_creation_message,
        &base.poll_creation_message_v2,
        &base.poll_creation_message_v3,
        &base.poll_creation_message_v5,
        &base.poll_creation_message_v6,
    ] {
        if let Some(poll) = poll.as_option() {
            return Some(poll);
        }
    }
    base.poll_creation_message_v4
        .as_option()
        .and_then(|wrapped| wrapped.message.as_option())
        .and_then(creation)
}

fn option_names(poll: &Creation) -> Vec<String> {
    poll.options
        .iter()
        .filter_map(|option| option.option_name.clone())
        .collect()
}

/// A poll as it is kept: (what it asks, its secret).
fn kept(wa: &Wa, chat: &str, id: &str) -> Option<(wa::Message, Vec<u8>)> {
    let raw = wa.store.raw(chat, id).ok().flatten()?.0?;
    let message = codec::message_decode(&raw).ok()?;
    let secret = message
        .message_context_info
        .as_option()?
        .message_secret
        .clone()?;
    creation(&message)?;
    Some((message, secret))
}

/// Who made a poll, as the poll's encryption names them. Ours: the id we use where it was
/// asked (the hidden one in a chat kept under hidden ids); either way the decryption also
/// tries the other one.
fn creator(wa: &Wa, client: &Client, chat: &str, poll: &Shown) -> Option<Jid> {
    if !poll.me {
        return poll.sender.parse().ok();
    }
    if let Some(kept) = wa.store.meta(&format!("poll-creator:{chat}:{}", poll.id)) {
        return kept.parse().ok();
    }
    let hidden = chat.ends_with("@lid") || is_group(chat);
    let own = if hidden {
        client.lid().or_else(|| client.pn())
    } else {
        client.pn()
    };
    own.map(|jid| jid.to_non_ad())
}

pub fn dress(wa: &Wa, chat: &str, shown: &mut Shown) {
    if shown.kind != "poll" {
        return;
    }
    let Some(raw) = wa
        .store
        .raw(chat, &shown.id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
    else {
        return;
    };
    let Ok(message) = codec::message_decode(&raw) else {
        return;
    };
    let Some(poll) = creation(&message) else {
        return;
    };
    shown.title = poll.name.clone().unwrap_or_default();
    shown.options = option_names(poll);
    shown.selectable = poll.selectable_options_count.unwrap_or(0);
    let hashes: Vec<String> = shown
        .options
        .iter()
        .map(|name| hex(&compute_option_hash(name)))
        .collect();
    shown.votes = vec![0; hashes.len()];
    shown.chosen = vec![false; hashes.len()];
    let mut voters: Vec<Vec<(String, String)>> = vec![Vec::new(); hashes.len()];
    let own = wa
        .client()
        .ok()
        .and_then(|client| client.lid())
        .map(|jid| jid.to_non_ad_string())
        .unwrap_or_default();
    let mut faceless = Vec::new();
    for (voter, name, chosen) in wa.store.votes(chat, &shown.id).unwrap_or_default() {
        let id = if voter.is_empty() {
            own.as_str()
        } else {
            voter.as_str()
        };
        if !id.is_empty() && !media::picture_known(&wa.pictures, id) {
            faceless.push(id.to_string());
        }
        let picture = media::cached_picture(&wa.pictures, id);
        for hash in chosen {
            if let Some(i) = hashes.iter().position(|h| *h == hash) {
                shown.votes[i] += 1;
                voters[i].push((name.clone(), picture.clone()));
                if voter.is_empty() {
                    shown.chosen[i] = true;
                }
            }
        }
    }
    shown.voters = voters;
    fetch_faces(wa, chat, &shown.id, faceless);
}

/// The pictures of a poll's voters that were never looked up, fetched; the poll told again
/// once any has come.
fn fetch_faces(wa: &Wa, chat: &str, poll: &str, faceless: Vec<String>) {
    if faceless.is_empty() {
        return;
    }
    let (Ok(wa), Ok(client)) = (wa.arc(), wa.client().cloned()) else {
        return;
    };
    let (chat, poll) = (chat.to_string(), poll.to_string());
    tokio::spawn(async move {
        let mut came = false;
        for jid in faceless.iter().filter_map(|id| id.parse::<Jid>().ok()) {
            came |= media::picture(&wa, &client, &jid).await.is_some();
        }
        if came && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(&chat, &poll)) {
            bus.message(&chat, shown).await;
        }
    });
}

fn compute_option_hash(name: &str) -> [u8; 32] {
    whatsapp_rust::wacore::poll::compute_option_hash(name)
}

/// Someone voted (`voter` is who; ours from another device of ours too): kept, and the
/// poll told again with its new count.
pub async fn on_vote(
    wa: &Wa,
    client: &Client,
    chat: &str,
    voter: &Jid,
    from_me: bool,
    update: &wa::message::PollUpdateMessage,
    ts_ms: i64,
) {
    let Some(key) = update.poll_creation_message_key.as_option() else {
        return;
    };
    let Some(id) = key.id.as_deref() else { return };
    let Some(vote) = update.vote.as_option() else {
        return;
    };
    let (Some(payload), Some(iv)) = (vote.enc_payload.as_deref(), vote.enc_iv.as_deref()) else {
        return;
    };
    let Some(poll) = wa.store.message(chat, id).ok().flatten() else {
        return;
    };
    let Some((_, secret)) = kept(wa, chat, id) else {
        return;
    };
    let Some(creator) = creator(wa, client, chat, &poll) else {
        return;
    };
    let ciphertext = PollVoteCiphertext {
        enc_payload: payload,
        enc_iv: iv,
    };
    let chosen = match client
        .polls()
        .decrypt_vote_raw(ciphertext, &secret, id, &creator, voter)
        .await
    {
        Ok(chosen) => chosen,
        Err(e) => return warn!("a vote in a poll: {e}"),
    };
    // (kept under the id history keeps them by, so one person is one voter)
    let who = if from_me {
        String::new()
    } else {
        wa.canon(client, voter).await
    };
    let ts = update.sender_timestamp_ms.unwrap_or(ts_ms);
    if wa
        .store
        .set_vote(chat, id, &who, &chosen, ts)
        .unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, id))
    {
        bus.message(chat, shown).await;
    }
}

/// The votes that came with a poll from the phone's history (there already readable).
pub async fn from_history(
    wa: &Wa,
    client: &Client,
    chat: &str,
    id: &str,
    updates: &[wa::PollUpdate],
) {
    for update in updates {
        let Some(key) = update.poll_update_message_key.as_option() else {
            continue;
        };
        let Some(vote) = update.vote.as_option() else {
            continue;
        };
        let who = if key.from_me == Some(true) {
            String::new()
        } else {
            match key.participant.as_deref().or(key.remote_jid.as_deref()) {
                Some(voter) if !voter.is_empty() => wa.canon_str(client, voter).await,
                _ => continue,
            }
        };
        let ts = update
            .sender_timestamp_ms
            .or(update.server_timestamp_ms)
            .unwrap_or(0);
        let _ = wa
            .store
            .set_vote(chat, id, &who, &vote.selected_options, ts);
    }
}

/// A poll from the history, kept with its secret (which history carries beside it).
pub fn with_secret(message: &wa::Message, secret: Option<&[u8]>) -> Vec<u8> {
    let mut message = message.clone();
    if let Some(secret) = secret.filter(|s| !s.is_empty()) {
        let mut context = message
            .message_context_info
            .as_option()
            .cloned()
            .unwrap_or_default();
        if context.message_secret.is_none() {
            context.message_secret = Some(secret.to_vec());
        }
        message.message_context_info = whatsapp_rust::buffa::MessageField::some(context);
    }
    codec::message_to_vec(&message)
}

/// Chooses `options` in a poll (none: takes the vote back).
pub async fn vote(wa: &Wa, chat: &str, id: &str, options: &[String]) -> Result<()> {
    let client = wa.client()?;
    let jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let poll = wa
        .store
        .message(chat, id)?
        .ok_or_else(|| anyhow!("no such poll"))?;
    let (message, secret) =
        kept(wa, chat, id).ok_or_else(|| anyhow!("this poll can't be answered here"))?;
    let asked = creation(&message).map(option_names).unwrap_or_default();
    if let Some(stranger) = options.iter().find(|o| !asked.contains(o)) {
        return Err(anyhow!("the poll has no option {stranger:?}"));
    }
    let creator = creator(wa, client, chat, &poll).ok_or_else(|| anyhow!("not signed in"))?;
    client
        .polls()
        .vote_raw(jid, id, &creator, &secret, options)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    let hashes: Vec<Vec<u8>> = options
        .iter()
        .map(|name| compute_option_hash(name).to_vec())
        .collect();
    wa.store
        .set_vote(chat, id, "", &hashes, now_secs() * 1000)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, id)) {
        bus.message(chat, shown).await;
    }
    Ok(())
}

/// Asks a poll: `selectable` how many may be chosen (0: any number). Returns its id.
pub async fn send(
    wa: &Wa,
    chat: &str,
    question: &str,
    options: &[String],
    selectable: u32,
) -> Result<String> {
    let client = wa.client()?;
    let jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    // (any number, to the library, is as many as there are options)
    let selectable = if selectable == 0 {
        options.len() as u32
    } else {
        selectable
    };
    let created = client
        .polls()
        .create(jid, question, options, selectable)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    let id = created.send_result().message_id.to_string();
    // kept with its secret, for the votes to come
    let mut kept = (*created.send_result().message).clone();
    let mut context = kept
        .message_context_info
        .as_option()
        .cloned()
        .unwrap_or_default();
    context.message_secret = Some(created.secret().as_bytes().to_vec());
    kept.message_context_info = whatsapp_rust::buffa::MessageField::some(context);
    let raw = codec::message_to_vec(&kept);
    wa.store.set_meta(
        &format!("poll-creator:{chat}:{id}"),
        &created.creator().to_non_ad_string(),
    )?;
    let text = format!("Poll: {question}");
    let message = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: now_secs(),
        kind: "poll",
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(&message, is_group(chat), true)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}
