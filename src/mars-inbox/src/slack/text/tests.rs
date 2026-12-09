use serde_json::json;

use super::*;

struct Known;

impl Names for Known {
    fn person(&self, id: &str) -> Option<String> {
        match id {
            "U1" => Some("Alice".into()),
            "U2" => Some("Frank Brown".into()),
            _ => None,
        }
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "general".into())
    }
    fn custom(&self, name: &str) -> bool {
        name == "partyparrot"
    }
}

impl Channels for Known {
    fn by_name(&self, name: &str) -> Option<String> {
        (name == "general").then(|| "C1".into())
    }
    fn is_channel(&self, id: &str) -> bool {
        id == "C1"
    }
}

#[test]
fn mrkdwn_reads_as_the_shell_writes() {
    let read = read_mrkdwn(
        "hey <@U1>, see <#C1> and <#C9|random>; <!here> <!subteam^S7|@eng> &amp; 1 &lt; 2 &gt; 0 :smile: :partyparrot: \
             :+1::skin-tone-3: at 10:30:45 <https://x.io/a?b=1&amp;c=2|the doc> <https://y.io> <mailto:a@b.co|a@b.co> \
             <!date^1392734382^{date}|Feb 18> *bold* _it_ ~gone~ `<@U1> :smile:`",
        &Known,
    );
    assert_eq!(
        read.text,
        "hey @Alice, see #general and #random; @here @eng & 1 < 2 > 0 😄 :partyparrot: 👍🏼 at 10:30:45 the doc \
             https://y.io a@b.co Feb 18 *bold* _it_ ~gone~ `@Alice :smile:`"
    );
    assert_eq!(
        read.mentions,
        ["Alice", "general", "random", "here", "eng", "Alice"]
    );
    assert_eq!(read.mention_ids, ["U1", "C1", "C9", "!here", "S7", "U1"]);
    assert_eq!(
        read.links,
        [("the doc".to_string(), "https://x.io/a?b=1&c=2".to_string())]
    );
    assert_eq!(read.emoji, ["partyparrot"]);
    assert_eq!(read_mrkdwn("<@U9> <@U8|bo>", &Known).text, "@U9 @bo");
}

#[test]
fn rich_text_reads_as_the_shell_writes() {
    let message = json!({
        "text": "fallback <!subteam^S7|@eng>",
        "blocks": [{"type": "rich_text", "elements": [
            {"type": "rich_text_section", "elements": [
                {"type": "text", "text": "Hi "},
                {"type": "user", "user_id": "U2"},
                {"type": "text", "text": " look ", "style": {"bold": true}},
                {"type": "link", "url": "https://x.io", "text": "here"},
                {"type": "text", "text": " "},
                {"type": "usergroup", "usergroup_id": "S7"},
                {"type": "text", "text": " "},
                {"type": "broadcast", "range": "channel"},
                {"type": "emoji", "name": "wave", "skin_tone": 2},
                {"type": "emoji", "name": "partyparrot"},
                {"type": "channel", "channel_id": "C1"},
                {"type": "text", "text": "\n"}
            ]},
            {"type": "rich_text_list", "style": "bullet", "elements": [
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "one", "style": {"italic": true, "strike": true}}]},
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "two", "style": {"code": true}}]}
            ]},
            {"type": "rich_text_list", "style": "ordered", "indent": 1, "elements": [
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "first"}]}
            ]},
            {"type": "rich_text_preformatted", "elements": [{"type": "text", "text": "let x = *1*;"}]},
            {"type": "rich_text_quote", "elements": [{"type": "text", "text": "said\nthis"}]}
        ]}]
    });
    let read = read_message(&message, &Known);
    assert_eq!(
        read.text,
        "Hi @Frank Brown *look* here @eng @channel👋🏻:partyparrot:#general\n- _~one~_\n- `two`\n  1. first\n```\nlet x = *1*;\n```\n> said\n> this"
    );
    assert_eq!(read.mention_ids, ["U2", "S7", "!channel", "C1"]);
    assert_eq!(read.mentions, ["Frank Brown", "eng", "channel", "general"]);
    assert_eq!(
        read.links,
        [("here".to_string(), "https://x.io".to_string())]
    );
    assert_eq!(read.emoji, ["partyparrot"]);
    let app = json!({"text": "Deploy *done*", "blocks": [{"type": "section", "text": {"type": "mrkdwn", "text": "x"}}]});
    assert_eq!(read_message(&app, &Known).text, "Deploy *done*");
}

#[test]
fn what_is_sent_is_mrkdwn() {
    assert_eq!(
        write(
            "hi @U0123ABC & @!here, @channel and @S07ENG in #C1 #general #nope <3",
            &Known
        ),
        "hi <@U0123ABC> &amp; <!here>, <!channel> and <!subteam^S07ENG> in <#C1> <#C1|general> #nope &lt;3"
    );
    assert_eq!(
        write("`@U0123ABC` a@U0123ABC.com email#C1", &Known),
        "`@U0123ABC` a@U0123ABC.com email#C1"
    );
    assert_eq!(write("```\n@here\n```", &Known), "```\n@here\n```");
    assert_eq!(
        write("*bold* _it_ ~gone~ @Alice. #C3PO", &Known),
        "*bold* _it_ ~gone~ @Alice. #C3PO"
    );
    assert_eq!(write("ping @U0123ABC.", &Known), "ping <@U0123ABC>.");
}
