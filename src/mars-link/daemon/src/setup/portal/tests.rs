use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::path::PathBuf;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::sync::watch;

use super::*;

const APP_BYTES: usize = 300 * 1024;
const CODE: &str = "mars-link:1:made-up";

struct Served {
    address: SocketAddr,
    sent: mpsc::UnboundedReceiver<Sent>,
    app: Vec<u8>,
    folder: PathBuf,
}

impl Drop for Served {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

async fn serving(name: &str) -> Served {
    let folder =
        std::env::temp_dir().join(format!("mars-link-portal-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let app: Vec<u8> = (0..APP_BYTES)
        .map(|index| u8::try_from(index % 251).unwrap())
        .collect();
    let app_path = folder.join("mars-link.apk");
    std::fs::write(&app_path, &app).unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let (sent_tx, sent) = mpsc::unbounded_channel();
    let (_code_tx, pairing_code) = watch::channel(Some(CODE.to_owned()));
    let portal = Portal {
        app: app_path,
        laptop: "marstop <&>".to_owned(),
        pairing_code,
        sent: sent_tx,
    };
    tokio::spawn(serve(listener, portal));
    Served {
        address,
        sent,
        app,
        folder,
    }
}

async fn ask(address: SocketAddr, request: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(answer[..split].to_vec()).unwrap();
    (head, answer[split + 4..].to_vec())
}

fn get(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: test\r\n\r\n")
}

#[test]
fn only_the_setup_hotspot_and_loopback_are_answered() {
    let yes = |s: &str| from_hotspot(s.parse().unwrap());
    assert!(yes("10.42.0.1"));
    assert!(yes("10.42.0.50"));
    assert!(yes("127.0.0.1"));
    assert!(yes("::1"));
    assert!(!yes("192.168.1.20"));
    assert!(!yes("10.43.0.1"));
    assert!(!yes("10.42.1.1"));
    assert!(!yes("172.16.0.5"));
}

#[tokio::test]
async fn any_other_host_is_sent_to_the_page() {
    let served = serving("redirect").await;
    let (head, body) = ask(
        served.address,
        &get("/generate_204", "connectivitycheck.gstatic.com"),
    )
    .await;
    assert!(head.starts_with("HTTP/1.1 302 Found\r\n"), "{head}");
    assert!(head.contains("\r\nLocation: http://10.42.0.1/"), "{head}");
    assert!(body.is_empty());
}

#[tokio::test]
async fn the_page_names_the_laptop_and_links_the_app_and_the_pairing_code() {
    let served = serving("page").await;
    let (head, body) = ask(served.address, &get("/", "10.42.0.1")).await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("Content-Type: text/html; charset=utf-8"));
    let page = String::from_utf8(body).unwrap();
    assert!(page.contains("marstop &lt;&amp;&gt;"));
    assert!(page.contains(r#"href="/mars-link.apk""#));
    assert!(page.contains(&format!(r#"href="{CODE}""#)));
    assert!(!page.contains("{{"));
    assert!(page.contains(r#"<p class="meta">0.3 MB</p>"#), "{page}");
}

#[tokio::test]
async fn the_app_downloads_whole_and_its_progress_is_told() {
    let mut served = serving("app").await;
    let (head, body) = ask(served.address, &get("/mars-link.apk", "10.42.0.1:80")).await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("Content-Type: application/vnd.android.package-archive"));
    assert!(head.contains(r#"Content-Disposition: attachment; filename="mars-link.apk""#));
    assert!(head.contains(&format!("Content-Length: {APP_BYTES}")));
    assert_eq!(body, served.app);
    let total = APP_BYTES as u64;
    let mut last = served.sent.recv().await.unwrap();
    assert_eq!(last, Sent { bytes: 0, total });
    while let Ok(sent) = served.sent.try_recv() {
        assert!(sent.bytes > last.bytes);
        last = sent;
    }
    assert_eq!(
        last,
        Sent {
            bytes: total,
            total
        }
    );
}

#[tokio::test]
async fn a_head_request_gets_the_size_and_no_download() {
    let mut served = serving("head").await;
    let request = "HEAD /mars-link.apk HTTP/1.1\r\nHost: 10.42.0.1\r\n\r\n";
    let (head, body) = ask(served.address, request).await;
    assert!(head.contains(&format!("Content-Length: {APP_BYTES}")));
    assert!(body.is_empty());
    assert!(served.sent.try_recv().is_err());
}

#[tokio::test]
async fn other_paths_and_methods_are_refused() {
    let served = serving("refused").await;
    let (head, _) = ask(served.address, &get("/favicon.ico", "10.42.0.1")).await;
    assert!(head.starts_with("HTTP/1.1 404 Not Found\r\n"), "{head}");
    let post = "POST / HTTP/1.1\r\nHost: 10.42.0.1\r\nContent-Length: 0\r\n\r\n";
    let (head, _) = ask(served.address, post).await;
    assert!(
        head.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"),
        "{head}"
    );
}

#[tokio::test]
async fn the_page_listens_on_the_setup_address_before_it_exists() {
    let listener = listener().unwrap();
    let address = listener.local_addr().unwrap();
    assert_eq!(address.ip().to_string(), PORTAL_HOST);
    assert!(LINK_PORTS.contains(&address.port()));
}

#[test]
fn the_host_is_read_without_its_port_and_case() {
    let request = parse_request(b"GET /a?b=c HTTP/1.1\r\nhOsT:  10.42.0.1:80 \r\n\r\n").unwrap();
    assert_eq!(
        request,
        Request {
            method: "GET".to_owned(),
            path: "/a".to_owned(),
            host: "10.42.0.1".to_owned(),
        }
    );
    let without_host = parse_request(b"GET / HTTP/1.0\r\n\r\n").unwrap();
    assert_eq!(route(&without_host), Answer::ToPortal);
}
