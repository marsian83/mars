use super::*;

fn fill(session: &SqlSession, rt: &tokio::runtime::Runtime) {
    rt.block_on(async {
        session.set_home_dc_id(4).await.unwrap();
        let mut dc = session.dc_option(4).unwrap().unwrap();
        dc.auth_key = Some([7; 256]);
        session.set_dc_option(&dc).await.unwrap();
        let me = PeerInfo::User {
            id: 42,
            auth: Some(PeerAuth::from_hash(99)),
            bot: Some(false),
            is_self: Some(true),
        };
        session.cache_peer(me).await.unwrap();
        let channel = PeerInfo::Channel {
            id: 5,
            auth: Some(PeerAuth::from_hash(-3)),
            kind: Some(ChannelKind::Megagroup),
        };
        session.cache_peer(channel).await.unwrap();
        session.cache_peer(PeerInfo::Chat { id: 6 }).await.unwrap();
        session
            .set_update_state(UpdateState::All(UpdatesState {
                pts: 1,
                qts: 2,
                date: 3,
                seq: 4,
                channels: vec![],
            }))
            .await
            .unwrap();
        session
            .set_update_state(UpdateState::Channel { id: 5, pts: 77 })
            .await
            .unwrap();
        session
            .set_update_state(UpdateState::Primary {
                pts: 10,
                date: 11,
                seq: 12,
            })
            .await
            .unwrap();
    });
}

fn check_updates_state(session: &SqlSession, rt: &tokio::runtime::Runtime) {
    rt.block_on(async {
        let state = session.updates_state().await.unwrap();
        assert_eq!(
            (state.pts, state.qts, state.date, state.seq),
            (10, 2, 11, 12)
        );
        assert_eq!(state.channels, vec![ChannelState { id: 5, pts: 77 }]);
    });
}

fn check_peers(session: &SqlSession, rt: &tokio::runtime::Runtime) {
    rt.block_on(async {
        let channel = session
            .peer(PeerId::channel_unchecked(5))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(channel.auth().map(PeerAuth::hash), Some(-3));
        assert!(
            session
                .peer(PeerId::chat_unchecked(6))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            session
                .peer(PeerId::user_unchecked(42))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            session
                .peer(PeerId::self_user())
                .await
                .unwrap()
                .map(|p| p.id()),
            Some(PeerId::user_unchecked(42))
        );
    });
}

#[test]
fn keeps_what_it_is_told() {
    let dir = std::env::temp_dir().join(format!("mars-tg-session-{}", std::process::id()));
    std::fs::remove_file(&dir).ok();
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    {
        let session = SqlSession::open(&dir).unwrap();
        assert!(!session.signed_in());
        fill(&session, &rt);
    }
    let session = SqlSession::open(&dir).unwrap();
    assert!(session.signed_in());
    assert_eq!(session.home_dc_id().unwrap(), 4);
    assert_eq!(
        session.dc_option(4).unwrap().unwrap().auth_key,
        Some([7; 256])
    );
    check_updates_state(&session, &rt);
    check_peers(&session, &rt);
    session.wipe().unwrap();
    assert!(!SqlSession::open(&dir).unwrap().signed_in());
    std::fs::remove_file(&dir).ok();
}
