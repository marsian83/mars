use super::meta::{absolute, metas, tidy, title_tag};
use super::*;

#[test]
fn addresses_in_text() {
    assert_eq!(
        first_url("look https://example.com/a?b=1, nice"),
        Some("https://example.com/a?b=1")
    );
    assert_eq!(
        first_url("(see www.example.org/x)."),
        Some("www.example.org/x")
    );
    assert_eq!(first_url("no link here"), None);
    assert_eq!(first_url("mailto:awww.x"), None);
}

#[test]
fn tags() {
    let html = r#"<html><head><title>Plain &amp; simple</title>
            <meta property="og:title" content="The &quot;real&quot; title">
            <meta content='About it' name=description>
            <meta property=og:image content="/pic.jpg"></head><body>"#;
    let m = metas(html);
    assert_eq!(m["og:title"], "The \"real\" title");
    assert_eq!(m["description"], "About it");
    assert_eq!(title_tag(html).as_deref(), Some("Plain & simple"));
    assert_eq!(
        absolute("https://a.com/x/y", "/pic.jpg"),
        "https://a.com/pic.jpg"
    );
    assert_eq!(
        absolute("https://a.com/x", "//cdn.b.com/p.png"),
        "https://cdn.b.com/p.png"
    );
    assert_eq!(tidy("a  b\n c", 10), "a b c");
}
