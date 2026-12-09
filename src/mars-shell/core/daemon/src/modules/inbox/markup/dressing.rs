
use serde_json::json;

use super::*;

fn dressed_text(m: &Value) -> String {
    let m = m.as_object().unwrap();
    message_rich(m["text"].as_str().unwrap(), m)
}

#[test]
fn named_links_and_custom_emoji_keep_the_marks_around_them() {
    let m = json!({"text": "*Read* the notes :parrot: now",
                       "links": [["the notes", "https://example.org/n?a=1&b=2"]],
                       "emoji": [[":parrot:", "/cache/parrot one.png"]]});
    assert_eq!(
        dressed_text(&m),
        "<b>Read</b> <a href=\"https://example.org/n?a=1&amp;b=2\">the notes</a> \
             <img src=\"file:///cache/parrot one.png\" width=\"18\" height=\"18\"> now"
    );
}

#[test]
fn a_channel_is_mentioned_with_its_sign_and_a_person_with_theirs() {
    let m = json!({"text": "@Alice see #design and #designers",
                       "mentions": ["Alice", "design"], "mention_ids": ["U01ALICE", "C01DESIGN"]});
    assert_eq!(
        dressed_text(&m),
        "<a href=\"mention:0\"><b>@Alice</b></a> see <a href=\"mention:1\"><b>#design</b></a> and #designers"
    );
}

#[test]
fn a_named_link_takes_whole_words_once_and_never_an_entity() {
    let m = json!({"text": "there & here, here",
                       "links": [["here", "https://a.example"], ["amp", "https://b.example"]]});
    assert_eq!(
        dressed_text(&m),
        "there &amp; <a href=\"https://a.example\">here</a>, here"
    );
}

#[test]
fn a_channel_needs_a_word_start_and_skips_entities() {
    let m = json!({"text": "x#x1 a\u{1}b #x1",
                       "mentions": ["x1"], "mention_ids": ["C01X"]});
    assert_eq!(
        dressed_text(&m),
        "x#x1 a&#x1;b <a href=\"mention:0\"><b>#x1</b></a>"
    );
}

#[test]
fn an_emoji_name_without_a_picture_stays_words() {
    let m = json!({"text": "so :parrot: much", "emoji": []});
    assert_eq!(dressed_text(&m), "so :parrot: much");
}
