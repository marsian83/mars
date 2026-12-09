
use super::{Body, html_cut, split, text_cut};

fn cut_html(html: &str) -> Option<(&str, &str)> {
    html_cut(html).map(|at| html.split_at(at))
}

#[test]
fn gmail_s_quote_folds_under_the_answer() {
    let html = r#"<div dir="ltr">Friday works.<div><br></div><div>Frank</div></div><br><div class="gmail_quote gmail_quote_container"><div dir="ltr" class="gmail_attr">On Tue, 17 Nov 2026 at 10:00, Alice Smith &lt;<a href="mailto:alice@example.com">alice@example.com</a>&gt; wrote:<br></div><blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex"><div dir="ltr">Lunch on Friday?</div></blockquote></div>"#;
    let text = "Friday works.\r\n\r\nFrank\r\n\r\nOn Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com>\r\nwrote:\r\n\r\n> Lunch on Friday?\r\n>\r\n";
    let body = split(Some(html), text, true);
    assert_eq!(body.text, "Friday works.\r\n\r\nFrank");
    assert!(body.quote.starts_with("On Tue, 17 Nov 2026"));
    assert!(body.quote.ends_with("> Lunch on Friday?\r\n>"));
    assert_eq!(
        body.html,
        r"<div>Friday works.<div><br></div><div>Frank</div></div><br>"
    );
    assert!(body.quote_html.starts_with("<div><div>On Tue, 17 Nov 2026"));
    assert!(
        body.quote_html
            .contains("<blockquote><div>Lunch on Friday?</div></blockquote>")
    );
}

#[test]
fn apple_mail_s_cited_blockquote_folds() {
    let html = r#"<html><head><meta http-equiv="content-type" content="text/html; charset=utf-8"></head><body dir="auto"><div dir="ltr">Sounds good, see you then.</div><div dir="ltr"><br><blockquote type="cite">On 17 Nov 2026, at 10:00, Alice Smith &lt;alice@example.com&gt; wrote:<br><br></blockquote></div><blockquote type="cite"><div dir="ltr">Lunch on Friday?</div></blockquote></body></html>"#;
    let (above, below) = cut_html(html).unwrap();
    assert!(above.ends_with("<div dir=\"ltr\"><br>"));
    assert!(below.starts_with("<blockquote type=\"cite\">On 17 Nov"));
    let body = split(Some(html), "Sounds good, see you then.", false);
    assert_eq!(body.text, "Sounds good, see you then.");
    assert!(body.quote.contains("Lunch on Friday?"));
}

#[test]
fn thunderbird_s_cite_prefix_starts_the_quote() {
    let html = r#"<p>Done, thanks.</p><div class="moz-cite-prefix">On 17/11/2026 10:00, Alice wrote:<br></div><blockquote type="cite" cite="mid:a1@example.com">Can you send the file?</blockquote>"#;
    let (above, below) = cut_html(html).unwrap();
    assert_eq!(above, "<p>Done, thanks.</p>");
    assert!(below.starts_with("<div class=\"moz-cite-prefix\">"));
}

#[test]
fn outlook_s_reply_header_starts_the_quote() {
    let web = r#"<div style="font-family:Aptos"><p>Approved.</p></div><div id="appendonsend"></div><hr style="display:inline-block;width:98%" tabindex="-1"><div id="divRplyFwdMsg" dir="ltr"><font face="Calibri"><b>From:</b> Alice Smith<br><b>Sent:</b> Tuesday, November 17, 2026 10:00<br><b>To:</b> Frank<br><b>Subject:</b> Budget</font></div><div>Can you approve the budget?</div>"#;
    let (above, below) = cut_html(web).unwrap();
    assert!(above.ends_with("<p>Approved.</p></div>"));
    assert!(below.starts_with("<div id=\"appendonsend\">"));
    assert!(below.ends_with("Can you approve the budget?</div>"));
    let desktop = r#"<div class="WordSection1"><p class="MsoNormal">Approved.<o:p></o:p></p><p class="MsoNormal"><o:p>&nbsp;</o:p></p><div><div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in"><p class="MsoNormal"><b>From:</b> Alice Smith &lt;alice@example.com&gt; <br><b>Sent:</b> Tuesday, November 17, 2026 10:00 AM<br><b>To:</b> Frank &lt;frank@example.com&gt;<br><b>Subject:</b> Budget<o:p></o:p></p></div></div><p class="MsoNormal">Can you approve the budget?<o:p></o:p></p></div>"#;
    let (above, below) = cut_html(desktop).unwrap();
    assert!(above.ends_with("&nbsp;</o:p></p>"));
    assert!(below.starts_with("<div><div style=\"border:none;border-top"));
}

#[test]
fn a_plain_answer_folds_from_its_on_wrote_line() {
    let text = "Friday works.\n\nOn Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com> wrote:\n> Lunch on Friday?\n> Or Monday.\n";
    let at = text_cut(text).unwrap();
    assert_eq!(&text[at..at + 7], "On Tue,");
    let body = split(None, text, true);
    assert_eq!(body, Body {
            text: "Friday works.".into(),
            quote: "On Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com> wrote:\n> Lunch on Friday?\n> Or Monday.".into(),
            ..Body::default()
        });
    let signed = "Yes.\n\nOn Mon, Alice wrote:\n\n> Coming?\n\n-- \nFrank\n";
    assert_eq!(&signed[..text_cut(signed).unwrap()], "Yes.\n\n");
    let german =
        "Ja.\n\nAm 17.11.2026 um 10:00 schrieb Alice Smith <alice@example.com>:\n> Kommst du?\n";
    assert!(text_cut(german).is_some());
}

#[test]
fn outlook_and_forwarded_plain_mail_fold_from_their_header() {
    let text = "Approved.\r\n\r\n________________________________\r\nFrom: Alice Smith <alice@example.com>\r\nSent: Tuesday, November 17, 2026 10:00\r\nTo: Frank\r\nSubject: Budget\r\n\r\nCan you approve it?\r\n";
    let at = text_cut(text).unwrap();
    assert!(text[at..].starts_with("_____"));
    let old = "Fine.\n\n-----Original Message-----\nFrom: Alice\nSent: Monday\nTo: Frank\n\nHi\n";
    assert!(text[..text_cut(text).unwrap()].ends_with("Approved.\r\n\r\n"));
    assert!(old[text_cut(old).unwrap()..].starts_with("-----Original"));
    let forwarded = "See below.\n\n---------- Forwarded message ---------\nFrom: Alice <alice@example.com>\nDate: Tue, 17 Nov 2026\nSubject: Menu\n\nThe menu.\n";
    assert!(forwarded[text_cut(forwarded).unwrap()..].starts_with("----------"));
}

#[test]
fn nothing_is_cut_that_would_hide_the_answer() {
    let only_quote = "On Tue, Alice wrote:\n> Lunch?\n";
    assert_eq!(text_cut(only_quote), None);
    let below = "Hi,\n\nOn Tue, Alice wrote:\n> Lunch?\n\nYes, Friday.\n";
    assert_eq!(text_cut(below), None);
    let interleaved = "On Tue, Alice wrote:\n> Lunch?\nYes.\n> Friday?\nNo, Monday.\n";
    assert_eq!(text_cut(interleaved), None);
    let forwarded_alone = r#"<div dir="ltr"><br><br><div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------<br>From: Alice</div><div>The menu.</div></div></div>"#;
    assert_eq!(html_cut(forwarded_alone), None);
    let between = r#"<div>See inline.</div><blockquote type="cite">Lunch?</blockquote><div>Yes.</div><blockquote type="cite">Friday?</blockquote><div>No.</div>"#;
    assert_eq!(html_cut(between), None);
    let plain_html = "<p>Meeting moved to 3pm. From: the office. Sent: by the bot.</p>";
    assert_eq!(html_cut(plain_html), None);
    let mentions = r#"<style>.gmail_quote{color:grey}</style><!-- <div class="gmail_quote"> --><p>Nothing quoted here.</p>"#;
    assert_eq!(html_cut(mentions), None);
    let body = split(
        Some("<p>Hello</p>"),
        "Hello\n\nOn Tue, Alice wrote:\n> hi\n",
        true,
    );
    assert_eq!(
        (body.text.as_str(), body.quote.as_str()),
        ("Hello\n\nOn Tue, Alice wrote:\n> hi\n", "")
    );
}

#[test]
fn a_plain_part_that_doesn_t_cut_follows_the_html() {
    let html = r#"<div>Sure.</div><div class="gmail_quote">On Tue, Alice wrote:<blockquote class="gmail_quote">Lunch?</blockquote></div>"#;
    let body = split(Some(html), "Sure.\n\nOn Tue, Alice wrote:\nLunch?", true);
    assert_eq!(body.text, "Sure.");
    assert!(body.quote.contains("Lunch?"));
    assert_eq!(body.html, "<div>Sure.</div>");
}
