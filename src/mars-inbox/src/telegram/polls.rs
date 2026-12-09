//! Polls: shown with their options and counts from the kept message, voted on by an
//! option's name (Telegram knows each by a few bytes the poll gave it), asked with
//! one choice or many. New counts (ours, others') are written into the kept message.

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

/// Each option's name and the bytes Telegram knows it by.
fn answers(poll: &tl::types::Poll) -> Vec<(&str, &[u8])> {
    poll.answers
        .iter()
        .filter_map(|answer| match answer {
            tl::enums::PollAnswer::Answer(answer) => {
                Some((text(&answer.text), answer.option.as_slice()))
            }
            _ => None,
        })
        .collect()
}

/// The bytes of the options named; an error names one the poll doesn't have.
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

/// The question (as title), the options, how many chose each, which you chose, and how many
/// may be chosen (1, or 0 for any number).
pub fn dress(poll: &Poll, shown: &mut Shown) {
    let answers = answers(&poll.raw);
    shown.title = text(&poll.raw.question).to_string();
    shown.options = answers.iter().map(|(name, _)| name.to_string()).collect();
    shown.selectable = if poll.raw.multiple_choice { 0 } else { 1 };
    shown.votes = vec![0; answers.len()];
    shown.chosen = vec![false; answers.len()];
    // (Telegram tells who voted only as a few faces, not per option)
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

/// New counts into a kept poll. "min" counts leave out which you chose: those stay as kept.
/// True when it changed.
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

/// A poll's new counts (Telegram's update for it, or its answer to a vote) into the kept
/// message, and to the shell.
pub async fn on_update(tg: &Tg, update: tl::types::UpdateMessagePoll) {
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

/// The poll updates among Telegram's answer to something.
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

/// Chooses `options` (by name) in a poll; none takes the vote back.
pub async fn vote(tg: &Tg, chat: &str, message: &str, options: &[String]) -> Result<()> {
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
        // (the answer's update may leave out where the poll is: it is this one)
        update.peer.get_or_insert_with(|| peer.id.into());
        update.msg_id.get_or_insert(msg_id);
        on_update(tg, update).await;
    }
    Ok(())
}

/// An id for a new poll (Telegram gives it its own; this one only has to be unlikely to repeat).
fn new_id() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    (nanos as i64 ^ i64::from(std::process::id()).rotate_left(32)) & i64::MAX
}

/// The poll as Telegram takes it: `selectable` 1 is one choice, anything else as many as you like.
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

/// Asks a poll in a chat; returns its id.
pub async fn send(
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
mod tests {
    use super::*;

    fn answer(name: &str, option: &[u8]) -> tl::enums::PollAnswer {
        tl::types::PollAnswer {
            text: tl::types::TextWithEntities {
                text: name.to_string(),
                entities: Vec::new(),
            }
            .into(),
            option: option.to_vec(),
            media: None,
            added_by: None,
            date: None,
        }
        .into()
    }

    fn voters(option: &[u8], count: i32, chosen: bool) -> tl::enums::PollAnswerVoters {
        tl::types::PollAnswerVoters {
            chosen,
            correct: false,
            option: option.to_vec(),
            voters: Some(count),
            recent_voters: None,
        }
        .into()
    }

    fn results(of: Vec<tl::enums::PollAnswerVoters>, min: bool) -> tl::types::PollResults {
        tl::types::PollResults {
            min,
            has_unread_votes: false,
            can_view_stats: false,
            results: Some(of),
            total_voters: None,
            recent_voters: None,
            solution: None,
            solution_entities: None,
            solution_media: None,
        }
    }

    fn poll() -> Poll {
        let mut raw = input_poll("Lunch?", &["Pizza".to_string(), "Dosa".to_string()], 1).unwrap();
        let tl::enums::Poll::Poll(raw) = &mut raw.poll;
        raw.answers = vec![answer("Pizza", b"0"), answer("Dosa", b"1")];
        Poll {
            raw: raw.clone(),
            raw_results: Box::new(results(
                vec![voters(b"0", 3, false), voters(b"1", 5, true)],
                false,
            )),
        }
    }

    #[test]
    fn shown_with_counts() {
        let mut shown = Shown::default();
        dress(&poll(), &mut shown);
        assert_eq!(shown.title, "Lunch?");
        assert_eq!(shown.options, ["Pizza", "Dosa"]);
        assert_eq!(shown.votes, [3, 5]);
        assert_eq!(shown.chosen, [false, true]);
        assert_eq!(shown.selectable, 1);
    }

    #[test]
    fn options_by_name() {
        let poll = poll();
        assert_eq!(
            chosen_bytes(&poll.raw, &["Dosa".to_string()]).unwrap(),
            [b"1".to_vec()]
        );
        assert!(chosen_bytes(&poll.raw, &[]).unwrap().is_empty());
        assert!(chosen_bytes(&poll.raw, &["Idli".to_string()]).is_err());
    }

    #[test]
    fn asked_with_one_choice_or_many() {
        let tl::enums::Poll::Poll(one) =
            input_poll("Q", &["a".into(), "b".into()], 1).unwrap().poll;
        let tl::enums::Poll::Poll(many) = input_poll("Q", &["a".into(), "b".into(), " ".into()], 0)
            .unwrap()
            .poll;
        assert!(!one.multiple_choice);
        assert!(many.multiple_choice);
        assert_eq!(many.answers.len(), 2);
        assert!(input_poll("Q", &["only".into()], 1).is_err());
        assert!(input_poll(" ", &["a".into(), "b".into()], 1).is_err());
    }

    #[test]
    fn min_counts_keep_your_choice() {
        let p = poll();
        let mut raw = tl::types::Message {
            out: false,
            mentioned: false,
            media_unread: false,
            silent: false,
            post: false,
            from_scheduled: false,
            legacy: false,
            edit_hide: false,
            pinned: false,
            noforwards: false,
            video_processing_pending: false,
            paid_suggested_post_stars: false,
            paid_suggested_post_ton: false,
            invert_media: false,
            offline: false,
            id: 7,
            from_id: None,
            from_boosts_applied: None,
            from_rank: None,
            peer_id: tl::types::PeerUser { user_id: 1 }.into(),
            saved_peer_id: None,
            fwd_from: None,
            via_bot_id: None,
            via_business_bot_id: None,
            guestchat_via_from: None,
            reply_to: None,
            date: 0,
            message: String::new(),
            media: Some(
                tl::types::MessageMediaPoll {
                    poll: p.raw.clone().into(),
                    results: (*p.raw_results).clone().into(),
                    attached_media: None,
                }
                .into(),
            ),
            reply_markup: None,
            entities: None,
            views: None,
            forwards: None,
            replies: None,
            edit_date: None,
            post_author: None,
            grouped_id: None,
            reactions: None,
            restriction_reason: None,
            ttl_period: None,
            quick_reply_shortcut_id: None,
            effect: None,
            factcheck: None,
            report_delivery_until_date: None,
            paid_message_stars: None,
            suggested_post: None,
            schedule_repeat_period: None,
            summary_from_language: None,
            rich_message: None,
        };
        let newer = results(vec![voters(b"0", 4, false), voters(b"1", 5, false)], true);
        assert!(apply(&mut raw, None, newer.into()));
        let Some(tl::enums::MessageMedia::Poll(media)) = raw.media else {
            panic!()
        };
        let mut shown = Shown::default();
        let tl::enums::PollResults::Results(results) = media.results;
        let tl::enums::Poll::Poll(raw_poll) = media.poll;
        dress(
            &Poll {
                raw: raw_poll,
                raw_results: results,
            },
            &mut shown,
        );
        assert_eq!(shown.votes, [4, 5]);
        assert_eq!(shown.chosen, [false, true]);
    }
}
