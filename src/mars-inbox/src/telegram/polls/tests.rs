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
    let tl::enums::Poll::Poll(one) = input_poll("Q", &["a".into(), "b".into()], 1).unwrap().poll;
    let tl::enums::Poll::Poll(many) = input_poll("Q", &["a".into(), "b".into(), " ".into()], 0)
        .unwrap()
        .poll;
    assert!(!one.multiple_choice);
    assert!(many.multiple_choice);
    assert_eq!(many.answers.len(), 2);
    assert!(input_poll("Q", &["only".into()], 1).is_err());
    assert!(input_poll(" ", &["a".into(), "b".into()], 1).is_err());
}

fn poll_message(media: tl::enums::MessageMedia) -> tl::types::Message {
    tl::types::Message {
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
        media: Some(media),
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
    }
}

#[test]
fn min_counts_keep_your_choice() {
    let p = poll();
    let media = tl::types::MessageMediaPoll {
        poll: p.raw.clone().into(),
        results: (*p.raw_results).clone().into(),
        attached_media: None,
    };
    let mut raw = poll_message(media.into());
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
