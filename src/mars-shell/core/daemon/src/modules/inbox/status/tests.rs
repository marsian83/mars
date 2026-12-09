use super::*;

const NOW: i64 = 1_794_729_600;

fn post(id: &str, me: bool, status: i64) -> Msg {
    json!({"id": id, "sender": if me { "" } else { "alice" }, "me": me, "ts": NOW - 60, "kind": "text", "status": status})
            .as_object()
            .unwrap()
            .clone()
}

#[test]
fn a_post_caption_is_the_words_after_its_label() {
    let posted = |kind: &str, words: &str| {
        let mut p = post("p", false, 1);
        p.insert("kind".into(), kind.into());
        p.insert("text".into(), words.into());
        post_row(&p)["caption"].clone()
    };
    assert_eq!(posted("image", "Photo: the hills"), "the hills");
    assert_eq!(posted("video", "Video"), "");
    assert_eq!(posted("text", "note: the hills"), "");
}

#[test]
fn a_post_is_unseen_only_while_theirs_and_not_yet_looked_at() {
    let mut book = Book::default();
    book.got(
        "WhatsApp",
        vec![
            post("fresh", false, 1),
            post("looked-at", false, SEEN),
            post("mine", true, 1),
        ],
    );
    let unseen: HashMap<String, bool> = book
        .people(NOW)
        .iter()
        .flat_map(|person| person.row(NOW)["posts"].as_array().unwrap().clone())
        .map(|post| {
            (
                post["id"].as_str().unwrap().to_string(),
                post["unseen"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        unseen,
        HashMap::from([
            ("fresh".to_string(), true),
            ("looked-at".to_string(), false),
            ("mine".to_string(), false),
        ])
    );
}
