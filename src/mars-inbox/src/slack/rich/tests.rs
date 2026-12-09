use super::*;

fn elements(mrkdwn: &str) -> Value {
    blocks(mrkdwn)[0]["elements"].clone()
}

#[test]
fn marks_and_names_become_elements() {
    let got =
        elements("hi *there* <@U1>, see <#C1|general> &amp; <https://x.io|this> :tada: `a*b`");
    assert_eq!(
        got[0]["elements"],
        json!([
            {"type": "text", "text": "hi "},
            {"type": "text", "text": "there", "style": {"bold": true}},
            {"type": "text", "text": " "},
            {"type": "user", "user_id": "U1"},
            {"type": "text", "text": ", see "},
            {"type": "channel", "channel_id": "C1"},
            {"type": "text", "text": " & "},
            {"type": "link", "url": "https://x.io", "text": "this"},
            {"type": "text", "text": " "},
            {"type": "emoji", "name": "tada"},
            {"type": "text", "text": " "},
            {"type": "text", "text": "a*b", "style": {"code": true}},
        ])
    );
}

#[test]
fn nested_marks_broadcasts_groups_and_bare_links() {
    let got =
        elements("*bold _both_* <!here> <!subteam^S1> at https://a.io/x. 2*3*4 snake_case_name");
    assert_eq!(
        got[0]["elements"][0],
        json!({"type": "text", "text": "bold ", "style": {"bold": true}})
    );
    assert_eq!(
        got[0]["elements"][1],
        json!({"type": "text", "text": "both", "style": {"bold": true, "italic": true}})
    );
    assert!(
        got[0]["elements"]
            .as_array()
            .unwrap()
            .contains(&json!({"type": "broadcast", "range": "here"}))
    );
    assert!(
        got[0]["elements"]
            .as_array()
            .unwrap()
            .contains(&json!({"type": "usergroup", "usergroup_id": "S1"}))
    );
    assert!(
        got[0]["elements"]
            .as_array()
            .unwrap()
            .contains(&json!({"type": "link", "url": "https://a.io/x"}))
    );
    assert_eq!(
        got[0]["elements"].as_array().unwrap().last().unwrap(),
        &json!({"type": "text", "text": ". 2*3*4 snake_case_name"})
    );
}

#[test]
fn quotes_lists_and_code_are_their_own_parts() {
    let got =
        elements("first\nsecond\n&gt; quoted\n- one\n- two\n```\nlet a = &lt;b&gt;;\n```\nlast");
    let kinds: Vec<&str> = got
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "rich_text_section",
            "rich_text_quote",
            "rich_text_list",
            "rich_text_preformatted",
            "rich_text_section"
        ]
    );
    assert_eq!(got[0]["elements"][0]["text"], "first\nsecond");
    assert_eq!(got[2]["elements"].as_array().unwrap().len(), 2);
    assert_eq!(got[3]["elements"][0]["text"], "let a = <b>;");
}
