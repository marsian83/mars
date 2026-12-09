use anyhow::{Result, anyhow, bail};
use grammers_client::media::Poll;
use grammers_client::message::InputMessage;
use grammers_tl_types::{self as tl, Serializable};
use log::warn;

use super::{Tg, sync};
use crate::store::Shown;

fn text(text: &tl::enums::TextWithEntities) -> &str {
    let tl::enums::TextWithEntities::Entities(text) = text;
    &text.text
}

fn answers(poll: &tl::types::Poll) -> Vec<(&str, &[u8])> {
    poll.answers
        .iter()
        .filter_map(|answer| match answer {
            tl::enums::PollAnswer::Answer(answer) => {
                Some((text(&answer.text), answer.option.as_slice()))
            }
            tl::enums::PollAnswer::InputPollAnswer(_) => None,
        })
        .collect()
}

fn chosen_bytes(poll: &tl::types::Poll, names: &[String]) -> Result<Vec<Vec<u8>>> {
    let answers = answers(poll);
    names
        .iter()
        .map(|name| {
            answers
                .iter()
                .find(|(option, _)| option == name)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| anyhow!("“{name}” isn't one of the poll's options"))
        })
        .collect()
}

pub(super) fn dress(poll: &Poll, shown: &mut Shown) {
    let answers = answers(&poll.raw);
    shown.title = text(&poll.raw.question).to_string();
    shown.options = answers.iter().map(|(name, _)| name.to_string()).collect();
    shown.selectable = u32::from(!poll.raw.multiple_choice);
    shown.votes = vec![0; answers.len()];
    shown.chosen = vec![false; answers.len()];
    shown.voters = vec![Vec::new(); answers.len()];
    for tl::enums::PollAnswerVoters::Voters(result) in poll.raw_results.results.iter().flatten() {
        if let Some(i) = answers
            .iter()
            .position(|(_, bytes)| *bytes == result.option.as_slice())
        {
            shown.votes[i] = u32::try_from(result.voters.unwrap_or(0)).unwrap_or(0);
            shown.chosen[i] = result.chosen;
        }
    }
}

fn apply(
    raw: &mut tl::types::Message,
    poll: Option<tl::enums::Poll>,
    results: tl::enums::PollResults,
) -> bool {
    let Some(tl::enums::MessageMedia::Poll(media)) = &mut raw.media else {
        return false;
    };
    let tl::enums::PollResults::Results(mut new) = results;
    if new.min {
        let tl::enums::PollResults::Results(old) = &media.results;
        let chosen: Vec<Vec<u8>> = old
            .results
            .iter()
            .flatten()
            .filter(|&tl::enums::PollAnswerVoters::Voters(v)| v.chosen)
            .map(|tl::enums::PollAnswerVoters::Voters(v)| v.option.clone())
            .collect();
        for tl::enums::PollAnswerVoters::Voters(v) in new.results.iter_mut().flatten() {
            v.chosen = chosen.contains(&v.option);
        }
    }
    let new = tl::enums::PollResults::Results(new);
    let poll = poll.unwrap_or_else(|| media.poll.clone());
    let changed = media.results != new || media.poll != poll;
    (media.results, media.poll) = (new, poll);
    changed
}

pub(super) async fn on_update(tg: &Tg, update: tl::types::UpdateMessagePoll) {
    let (Some(peer), Some(id)) = (update.peer, update.msg_id) else {
        return;
    };
    let chat = sync::chat_id(grammers_session::types::PeerId::from(peer));
    let id = id.to_string();
    let kept = tg
        .store
        .raw(&chat, &id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
        .and_then(|raw| sync::decode(&raw));
    let Some(tl::enums::Message::Message(mut raw)) = kept else {
        return;
    };
    if apply(&mut raw, update.poll, update.results) {
        if let Err(e) = tg
            .store
            .set_raw(&chat, &id, &tl::enums::Message::Message(raw).to_bytes())
        {
            warn!("keeping a poll's counts: {e}");
            return;
        }
        tg.announce_message(&chat, &id).await;
    }
}

fn poll_updates(updates: tl::enums::Updates) -> Vec<tl::types::UpdateMessagePoll> {
    let all = match updates {
        tl::enums::Updates::Updates(u) => u.updates,
        tl::enums::Updates::Combined(u) => u.updates,
        tl::enums::Updates::UpdateShort(u) => vec![u.update],
        _ => Vec::new(),
    };
    all.into_iter()
        .filter_map(|update| match update {
            tl::enums::Update::MessagePoll(poll) => Some(poll),
            _ => None,
        })
        .collect()
}

pub(super) async fn vote(tg: &Tg, chat: &str, message: &str, options: &[String]) -> Result<()> {
    let kept = tg
        .store
        .raw(chat, message)?
        .and_then(|(raw, _)| raw)
        .and_then(|raw| sync::decode(&raw));
    let Some(tl::enums::Message::Message(raw)) = kept else {
        bail!("that poll isn't here")
    };
    let Some(tl::enums::MessageMedia::Poll(media)) = &raw.media else {
        bail!("that message isn't a poll")
    };
    let tl::enums::Poll::Poll(poll) = &media.poll;
    if poll.closed {
        bail!("that poll is closed");
    }
    let chosen = chosen_bytes(poll, options)?;
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let msg_id = sync::message_id(message)?;
    let updates = client
        .invoke(&tl::functions::messages::SendVote {
            peer: peer.into(),
            msg_id,
            options: chosen,
        })
        .await?;
    for mut update in poll_updates(updates) {
        update.peer.get_or_insert_with(|| peer.id.into());
        update.msg_id.get_or_insert(msg_id);
        on_update(tg, update).await;
    }
    Ok(())
}

fn new_id() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let low_bits = u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or(0);
    let nanos = i64::from_ne_bytes(low_bits.to_ne_bytes());
    (nanos ^ i64::from(std::process::id()).rotate_left(32)) & i64::MAX
}

fn input_poll(
    question: &str,
    options: &[String],
    selectable: u32,
) -> Result<tl::types::InputMediaPoll> {
    let question = question.trim();
    let options: Vec<&str> = options
        .iter()
        .map(|o| o.trim())
        .filter(|o| !o.is_empty())
        .collect();
    if question.is_empty() {
        bail!("the poll has no question");
    }
    if options.len() < 2 {
        bail!("a poll needs two options at least");
    }
    let with = |text: &str| -> tl::enums::TextWithEntities {
        tl::types::TextWithEntities {
            text: text.to_string(),
            entities: Vec::new(),
        }
        .into()
    };
    let poll = tl::types::Poll {
        id: new_id(),
        closed: false,
        public_voters: false,
        multiple_choice: selectable != 1,
        quiz: false,
        open_answers: false,
        revoting_disabled: false,
        shuffle_answers: false,
        hide_results_until_close: false,
        creator: false,
        subscribers_only: false,
        question: with(question),
        answers: options
            .iter()
            .map(|&o| {
                tl::types::InputPollAnswer {
                    text: with(o),
                    media: None,
                }
                .into()
            })
            .collect(),
        close_period: None,
        close_date: None,
        countries_iso2: None,
        hash: 0,
    };
    Ok(tl::types::InputMediaPoll {
        poll: poll.into(),
        correct_answers: None,
        attached_media: None,
        solution: None,
        solution_entities: None,
        solution_media: None,
    })
}

pub(super) async fn send(
    tg: &Tg,
    chat: &str,
    question: &str,
    options: &[String],
    selectable: u32,
) -> Result<String> {
    let media = input_poll(question, options, selectable)?;
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let sent = client
        .send_message(
            peer,
            InputMessage::new()
                .media(media)
                .reply_to(tg.reply_in(chat, "")),
        )
        .await?;
    Ok(tg.sent(&sent).await)
}

#[cfg(test)]
mod tests;
