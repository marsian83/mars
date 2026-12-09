use super::request::{self, Front, Request};

#[test]
fn front_door_words_make_one_request() {
    assert_eq!(
        request::front(&["open", "/t/a.png", "file:///u%20v.jpg", "--token", "T"]),
        Some(Front::Open(Request {
            paths: vec!["/t/a.png".into(), "/u v.jpg".into()],
            order: None,
            token: Some("T".into()),
        }))
    );
    assert_eq!(
        request::front(&["open"]),
        Some(Front::Open(Request::default()))
    );
    assert_eq!(request::front(&["close"]), Some(Front::Close));
    assert_eq!(request::front(&["toggle"]), None);
    assert_eq!(request::front(&[]), None);
}

#[test]
fn only_absolute_paths_and_file_uris_are_kept() {
    let cleaned = Request {
        paths: vec![
            "relative.png".into(),
            "~/x.png".into(),
            "trash:".into(),
            "/a.png".into(),
            "file:///b.pdf".into(),
            "http://host/c.png".into(),
        ],
        order: Some(String::new()),
        token: Some(String::new()),
    }
    .cleaned();
    assert_eq!(
        cleaned,
        Request {
            paths: vec!["/a.png".into(), "/b.pdf".into()],
            order: None,
            token: None,
        }
    );
}

#[test]
fn a_request_with_no_paths_left_is_empty() {
    let cleaned = Request {
        paths: vec!["relative.png".into()],
        order: Some("modified-desc".into()),
        token: None,
    }
    .cleaned();
    assert!(cleaned.is_empty());
}
