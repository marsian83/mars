use super::meta::{absolute, metas, tidy, title_tag};
use super::*;
use crate::public_agent::{public_agent, stand_in};
use std::net::TcpListener;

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
        absolute("https://a.com/x/y", "/pic.jpg").as_deref(),
        Some("https://a.com/pic.jpg")
    );
    assert_eq!(
        absolute("https://a.com/x", "//cdn.b.com/p.png").as_deref(),
        Some("https://cdn.b.com/p.png")
    );
    assert_eq!(tidy("a  b\n c", 10), "a b c");
}

#[test]
fn a_quoted_value_may_hold_a_closing_bracket() {
    let html = r#"<meta property="og:title" content="Settings > Privacy">
            <meta content='a > "b"' name="description"><meta name="after" content="kept">"#;
    let m = metas(html);
    assert_eq!(m["og:title"], "Settings > Privacy");
    assert_eq!(m["description"], "a > \"b\"");
    assert_eq!(m["after"], "kept");
}

#[test]
fn a_quote_left_open_ends_at_the_next_bracket() {
    let m = metas(r#"<meta name="a" content="open><p>it goes on</p>"#);
    assert_eq!(m["a"], "open");
}

#[test]
fn a_relative_picture_belongs_to_its_pages_folder() {
    assert_eq!(
        absolute("https://a.com/blog/post?x=1", "cover.jpg").as_deref(),
        Some("https://a.com/blog/cover.jpg")
    );
    assert_eq!(
        absolute("https://a.com/blog/post", "../b/cover.jpg").as_deref(),
        Some("https://a.com/b/cover.jpg")
    );
    assert_eq!(
        absolute("https://a.com/x", "http://b.com/c.png").as_deref(),
        Some("http://b.com/c.png")
    );
    assert_eq!(
        absolute("https://a.com/x", "data:image/png;base64,AA"),
        None
    );
}

#[test]
fn a_redirected_page_is_known_by_where_it_ended() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for answer in [
            "HTTP/1.1 302 Found\r\nLocation: /blog/post\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi",
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stand_in::reply(&mut stream, answer);
        }
    });
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .build()
        .new_agent();
    let page = page::get(&agent, &format!("{host}/short"), 1024).unwrap();
    server.join().unwrap();
    assert_eq!(page.body, b"hi");
    assert_eq!(page.address, format!("{host}/blog/post"));
}

#[test]
fn a_page_inside_our_own_network_is_not_asked_for() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let agent = public_agent(ureq::Agent::config_builder().proxy(None).build());
    for host in ["127.0.0.1", "localhost", "[::ffff:127.0.0.1]"] {
        let page = format!("http://{host}:{port}/");
        assert!(make(&agent, &page, String::new()).is_none(), "{host}");
        assert!(listener.accept().is_err(), "{host}");
    }
}

fn agent_behind(proxy: ureq::Proxy) -> ureq::Agent {
    public_agent(
        ureq::Agent::config_builder()
            .timeout_global(Some(FETCH))
            .proxy(Some(proxy))
            .build(),
    )
}

#[test]
fn a_page_that_redirects_into_our_own_network_is_not_followed() {
    let (proxy, served) = stand_in::proxy(stand_in::REDIRECT_INSIDE);
    let page = page::get(&agent_behind(proxy), "http://example.com/short", 1024);
    assert!(page.is_none());
    assert!(!stand_in::was_asked_again(served));
}

#[test]
fn a_picture_a_page_names_inside_our_own_network_is_not_asked_for() {
    let html =
        r#"<title>Lunch</title><meta property="og:image" content="http://192.168.1.1/a.png">"#;
    let (proxy, served) = stand_in::proxy(&format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    ));
    let preview = make(&agent_behind(proxy), "http://example.com/", String::new()).unwrap();
    assert_eq!(preview.title, "Lunch");
    assert!(preview.small.is_none());
    assert!(!stand_in::was_asked_again(served));
}
