use super::*;

fn row(id: u64, state: &str, done: u64, total: u64) -> Row {
    (
        id,
        "phone-key".into(),
        true,
        state.into(),
        done,
        total,
        String::new(),
    )
}

fn states(transfers: &Transfers) -> Vec<(u64, String)> {
    transfers
        .json(&|_| "Phone".into())
        .iter()
        .map(|t| {
            (
                t["id"].as_u64().unwrap(),
                t["state"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn rows_merge_by_id_and_the_newest_comes_first() {
    let mut transfers = Transfers::default();
    assert_eq!(transfers.merge(row(1, "sending", 0, 10)), Arrival::New);
    assert_eq!(transfers.merge(row(2, "sending", 0, 10)), Arrival::New);
    assert_eq!(transfers.merge(row(1, "done", 10, 10)), Arrival::Known);
    assert_eq!(
        states(&transfers),
        [(2, "sending".into()), (1, "done".into())]
    );
    assert_eq!(transfers.finished(), 1);
}

#[test]
fn each_transfer_has_its_second_line_ready() {
    let mut transfers = Transfers::default();
    transfers.merge((
        1,
        "k".into(),
        true,
        "sending".into(),
        312_000_000,
        840_000_000,
        String::new(),
    ));
    transfers.merge((
        2,
        "k".into(),
        false,
        "done".into(),
        6_100_000,
        6_100_000,
        "/d/a.jpg".into(),
    ));
    transfers.merge((
        3,
        "k".into(),
        true,
        "canceled".into(),
        1_000_000,
        4_000_000,
        String::new(),
    ));
    transfers.merge((
        4,
        "k".into(),
        true,
        "failed".into(),
        0,
        9,
        "the link dropped".into(),
    ));
    let lines: Vec<(Value, Value)> = transfers
        .json(&|_| "Tab".into())
        .iter()
        .map(|t| (t["detail"].clone(), t["sized"].clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (json!("Failed · the link dropped"), json!(false)),
            (json!("Cancelled"), json!(true)),
            (json!(""), json!(true)),
            (json!("To Tab"), json!(true)),
        ]
    );
}

#[test]
fn only_a_received_file_names_where_it_was_saved() {
    let mut transfers = Transfers::default();
    transfers.merge((1, "k".into(), false, "done".into(), 9, 9, "/d/a.jpg".into()));
    transfers.merge((
        2,
        "k".into(),
        false,
        "receiving".into(),
        1,
        9,
        String::new(),
    ));
    transfers.merge(row(3, "done", 9, 9));
    let paths: Vec<Value> = transfers
        .json(&|_| "Tab".into())
        .iter()
        .map(|t| t["path"].clone())
        .collect();
    assert_eq!(paths, [Value::Null, Value::Null, json!("/d/a.jpg")]);
}

#[test]
fn a_transfer_is_stamped_once_when_it_ends() {
    let mut transfers = Transfers::default();
    let ended = |transfers: &Transfers| transfers.json(&|_| "Tab".into())[0]["ended"].clone();
    transfers.merge(row(1, "sending", 1, 9));
    assert_eq!(ended(&transfers), Value::Null);
    transfers.merge(row(1, "done", 9, 9));
    let stamp = ended(&transfers);
    assert!(stamp.as_i64().is_some_and(|ms| ms > 0));
    transfers.merge(row(1, "done", 9, 9));
    assert_eq!(ended(&transfers), stamp);
}

#[test]
fn progress_spans_the_running_transfers_only() {
    let mut transfers = Transfers::default();
    assert!((transfers.progress() - NO_PROGRESS).abs() < f64::EPSILON);
    transfers.merge(row(1, "sending", 30, 100));
    transfers.merge(row(2, "sending", 70, 100));
    transfers.merge(row(3, "done", 5, 5));
    assert!((transfers.progress() - 0.5).abs() < f64::EPSILON);
}

#[test]
fn a_name_told_before_the_first_row_is_kept_for_it() {
    let mut transfers = Transfers::default();
    transfers.name(7, "photo.jpg".into());
    transfers.merge(row(7, "sending", 0, 10));
    transfers.merge(row(7, "sending", 5, 10));
    assert_eq!(transfers.json(&|_| String::new())[0]["name"], "photo.jpg");
}

#[test]
fn a_received_file_is_named_after_where_it_was_saved() {
    let mut transfers = Transfers::default();
    transfers.merge((
        4,
        "k".into(),
        false,
        "done".into(),
        9,
        9,
        "/home/x/Downloads/a b.pdf".into(),
    ));
    assert_eq!(transfers.json(&|_| String::new())[0]["name"], "a b.pdf");
    assert_eq!(
        transfers.saved_file(4),
        Some(Path::new("/home/x/Downloads/a b.pdf"))
    );
}

#[test]
fn a_restarted_service_fails_what_it_no_longer_lists_and_clearing_keeps_running_ones() {
    let mut transfers = Transfers::default();
    transfers.merge(row(1, "sending", 0, 10));
    transfers.merge(row(2, "sending", 0, 10));
    transfers.merge(row(3, "refused", 0, 10));
    let new_keys = transfers.running_now(vec![row(2, "sending", 4, 10), row(5, "sending", 0, 1)]);
    assert_eq!(new_keys, ["phone-key"]);
    assert_eq!(
        states(&transfers),
        [
            (5, "sending".into()),
            (3, "refused".into()),
            (2, "sending".into()),
            (1, "failed".into())
        ]
    );
    transfers.clear_finished();
    assert_eq!(
        states(&transfers),
        [(5, "sending".into()), (2, "sending".into())]
    );
    assert!(transfers.is_running(2));
    assert!(!transfers.is_running(1));
}
