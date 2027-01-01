use serde_json::json;
use std::sync::{Arc, Mutex};

use super::pending_launch::{EXIT_GRACE, GAVE_UP_HOLD, GIVE_UP_AFTER, STARTING_TEXT_AFTER, sample};
use super::*;

fn recorded() -> (Eval, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    (Eval::Recorded(Arc::clone(&sent)), sent)
}

fn sent_so_far(sent: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    std::mem::take(&mut *sent.lock().unwrap())
}

async fn start(board: &mut Board, eval: &Eval, token: &str, mars: bool, now: Instant) {
    let (started, identity) = sample(token, mars, &["zen", "zen-browser"]);
    let launch = PendingLaunch::new(started, identity, &[], now);
    admit(board, eval, launch).await;
}

async fn start_with_open(eval: &Eval, board: &mut Board, token: &str, asked: Asked) {
    let (mut started, identity) = sample(token, false, &["zen"]);
    started.desktop_id = "zen.desktop".into();
    started.asked = asked;
    let launch = PendingLaunch::new(started, identity, &["zen".to_string()], Instant::now());
    admit(board, eval, launch).await;
}

#[tokio::test]
async fn a_launch_reserves_and_claims_in_one_eval_for_its_classes() {
    let (eval, sent) = recorded();
    let mut board = Board::default();
    start(&mut board, &eval, "ab12", false, Instant::now()).await;
    assert_eq!(
        sent_so_far(&sent),
        [concat!(
            "local p = hl.plugin and hl.plugin.mars_hyprskeleton; ",
            "if not p then error('mars_hyprskeleton is not loaded') end; ",
            "local ok, why = p.reserve(\"ab12\", nil, nil, \"Sample\", false, \"zen\", ",
            "\"app-Hyprland-sample-ab12.scope\", 150, nil, nil); ",
            "if not ok then error(tostring(why)) end; ",
            "ok, why = p.claim_next(\"ab12\", \"^(?:[zZ][eE][nN]|[zZ][eE][nN]-[bB][rR][oO][wW][sS][eE][rR])$\"); ",
            "if not ok then p.release(\"ab12\"); error(tostring(why)) end"
        )]
    );
}

#[tokio::test]
async fn captions_follow_the_phases_and_the_release_comes_with_the_removal() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);

    eval.apply(board.advance(start_at + STARTING_TEXT_AFTER))
        .await;
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.set_caption(\"t\", \"Sample is starting\")"]
    );

    let gave_up = start_at + GIVE_UP_AFTER;
    eval.apply(board.advance(gave_up)).await;
    assert_eq!(
        sent_so_far(&sent),
        [
            "local p = hl.plugin.mars_hyprskeleton; p.set_caption(\"t\", \"Sample didn't open a window\")"
        ]
    );

    eval.apply(board.advance(gave_up + GAVE_UP_HOLD)).await;
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.release(\"t\")"]
    );
}

#[tokio::test]
async fn a_claimed_launch_sends_nothing_more() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);
    board.claimed("t");
    eval.apply(board.advance(start_at + GIVE_UP_AFTER + GAVE_UP_HOLD))
        .await;
    assert!(sent_so_far(&sent).is_empty());
}

#[tokio::test]
async fn an_open_app_launched_plainly_gets_no_card() {
    let (eval, sent) = recorded();
    let mut board = Board::default();
    start_with_open(&eval, &mut board, "plain", Asked::AnyWindow).await;
    assert!(sent_so_far(&sent).is_empty());
    assert!(board.rows().is_empty());
}

#[tokio::test]
async fn each_new_window_of_an_open_app_gets_its_own_card_and_window() {
    let (eval, sent) = recorded();
    let mut board = Board::default();
    start_with_open(&eval, &mut board, "one", Asked::NewWindow).await;
    start_with_open(&eval, &mut board, "two", Asked::NewWindow).await;
    let reserved = sent_so_far(&sent);
    assert_eq!(reserved.len(), 2, "{reserved:?}");
    assert!(reserved[0].contains("p.reserve(\"one\""), "{reserved:?}");
    assert!(reserved[1].contains("p.reserve(\"two\""), "{reserved:?}");
    eval.apply(board.window_opened("zen")).await;
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.release(\"one\")"]
    );
    assert_eq!(board.rows().len(), 1);
    assert_eq!(board.rows()[0]["id"], "two");
}

#[tokio::test]
async fn a_window_that_beat_the_card_ends_its_launch_with_nothing_more_to_send() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);
    board.claimed("t");
    board.slot_released("t");
    assert!(board.rows().is_empty());
    eval.apply(board.advance(start_at + GIVE_UP_AFTER + GAVE_UP_HOLD))
        .await;
    assert!(sent_so_far(&sent).is_empty());
}

#[tokio::test]
async fn a_window_or_an_exit_with_a_window_releases_the_slot() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "a", false, start_at).await;
    start(&mut board, &eval, "b", false, start_at).await;
    sent_so_far(&sent);
    eval.apply(board.window_opened("Zen")).await;
    eval.apply(board.window_opened("Zen")).await;
    assert_eq!(sent_so_far(&sent).len(), 2);
    assert!(board.rows().is_empty());
    start(&mut board, &eval, "c", false, start_at).await;
    sent_so_far(&sent);
    eval.apply(board.process_exited("c", start_at, &["zen".to_string()]))
        .await;
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.release(\"c\")"]
    );
}

#[tokio::test]
async fn an_exit_without_a_window_gives_up_with_a_caption_then_releases() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);
    eval.apply(board.process_exited("t", start_at, &[])).await;
    eval.apply(board.advance(start_at + EXIT_GRACE)).await;
    eval.apply(board.advance(start_at + EXIT_GRACE + GAVE_UP_HOLD))
        .await;
    let sent = sent_so_far(&sent);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains("didn't open a window"));
    assert!(sent[1].contains("p.release"));
}

#[tokio::test]
async fn our_own_windows_get_a_card_without_text() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "m", true, start_at).await;
    let reserved = sent_so_far(&sent);
    assert_eq!(reserved.len(), 1);
    assert!(
        reserved[0].contains("p.reserve(\"m\", nil, nil, \"Sample\", true, \"zen\", "),
        "{reserved:?}"
    );
    eval.apply(board.advance(start_at + STARTING_TEXT_AFTER))
        .await;
    eval.apply(board.advance(start_at + GIVE_UP_AFTER)).await;
    assert!(sent_so_far(&sent).is_empty());
    eval.apply(board.advance(start_at + GIVE_UP_AFTER + GAVE_UP_HOLD))
        .await;
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.release(\"m\")"]
    );
    assert!(board.rows().is_empty());
}

#[tokio::test]
async fn a_later_launch_of_a_waiting_app_joins_its_card() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "first", true, start_at).await;
    sent_so_far(&sent);
    eval.apply(board.process_exited("first", start_at, &[]))
        .await;
    let (mut started, identity) = sample("later", true, &["zen"]);
    started.desktop_id = "first.desktop".into();
    let later = PendingLaunch::new(started, identity, &[], start_at);
    admit(&mut board, &eval, later).await;
    assert!(sent_so_far(&sent).is_empty(), "one card for the app");
    let rows = board.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "first");
    eval.apply(board.advance(start_at + EXIT_GRACE)).await;
    assert_eq!(board.rows()[0]["phase"], "waiting");
    eval.apply(board.process_exited("later", start_at + EXIT_GRACE, &[]))
        .await;
    eval.apply(board.advance(start_at + EXIT_GRACE * 2)).await;
    assert_eq!(board.rows()[0]["phase"], "gave_up");
}

#[tokio::test]
async fn only_a_waiting_card_of_the_app_is_asked_to_come_back() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "a", false, start_at).await;
    sent_so_far(&sent);

    assert!(bring_back(&board, &eval, "other.desktop").await.is_err());
    assert!(sent_so_far(&sent).is_empty());

    bring_back(&board, &eval, "a.desktop").await.unwrap();
    assert_eq!(
        sent_so_far(&sent),
        ["if not hl.plugin.mars_hyprskeleton.bring_back(\"a\") then error('not minimized') end"]
    );

    board.slot_released("a");
    assert!(bring_back(&board, &eval, "a.desktop").await.is_err());
    assert!(sent_so_far(&sent).is_empty());
}

#[tokio::test]
async fn a_class_hint_that_is_empty_goes_to_the_plugin_as_nil() {
    let (eval, sent) = recorded();
    let (started, mut identity) = sample("n", false, &["zen"]);
    identity.class_hint = String::new();
    let launch = PendingLaunch::new(started, identity, &[], Instant::now());
    admit(&mut Board::default(), &eval, launch).await;
    assert!(sent_so_far(&sent)[0].contains("p.reserve(\"n\", nil, nil, \"Sample\", false, nil, "));
}

#[tokio::test]
async fn a_slot_the_plugin_released_is_not_released_again() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);
    board.slot_released("t");
    eval.apply(board.advance(start_at + STARTING_TEXT_AFTER))
        .await;
    eval.apply(board.advance(start_at + GIVE_UP_AFTER + GAVE_UP_HOLD))
        .await;
    assert!(sent_so_far(&sent).is_empty());
}

#[tokio::test]
async fn a_cancel_after_the_plugin_let_go_sends_nothing_and_ends_the_launch() {
    let (eval, sent) = recorded();
    let (mut board, start_at) = (Board::default(), Instant::now());
    start(&mut board, &eval, "t", false, start_at).await;
    sent_so_far(&sent);
    board.slot_released("t");
    let launch = board.take("t").unwrap();
    eval.apply(board::release_of(&launch).into_iter().collect())
        .await;
    assert!(sent_so_far(&sent).is_empty());
    assert!(board.rows().is_empty());
}

#[tokio::test]
async fn a_failed_launch_ends_at_once_and_lets_its_card_go() {
    let (eval, sent) = recorded();
    let mut board = Board::default();
    start(&mut board, &eval, "t", false, Instant::now()).await;
    sent_so_far(&sent);
    failed(&mut board, &eval, json!({"token": "t"}))
        .await
        .unwrap();
    assert!(board.rows().is_empty());
    assert_eq!(
        sent_so_far(&sent),
        ["local p = hl.plugin.mars_hyprskeleton; p.release(\"t\")"]
    );
    failed(&mut board, &eval, json!({"token": "t"}))
        .await
        .unwrap();
    assert!(sent_so_far(&sent).is_empty());
}

#[test]
fn open_classes_are_lowercased_from_both_class_fields_and_skip_unmapped() {
    let clients = json!([
        {"class": "Zen", "initialClass": "zen", "mapped": true},
        {"class": "", "initialClass": "Ghostty"},
        {"class": "gone", "initialClass": "gone", "mapped": false},
    ]);
    assert_eq!(classes_of(&clients), ["zen", "zen", "ghostty"]);
}

#[test]
fn a_clients_answer_that_is_not_a_list_has_no_classes() {
    assert!(classes_of(&Value::Null).is_empty());
}
