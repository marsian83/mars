use std::fmt::Write;
use std::io;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mars_link_core::accepted;
use mars_link_proto::LINK_PORTS;
use socket2::Domain;
use socket2::Protocol;
use socket2::Socket;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time;

const PORTAL_ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 42, 0, 1);
const PORTAL_HOST: &str = "10.42.0.1";
const PORTAL_URL: &str = "http://10.42.0.1/";
const APP_PATH: &str = "/mars-link.apk";
const APP_TYPE: &str = "application/vnd.android.package-archive";
const APP_DISPOSITION: &str = "attachment; filename=\"mars-link.apk\"";
const PAGE_TYPE: &str = "text/html; charset=utf-8";
const PAGE: &str = include_str!("portal.html");
const LONGEST_REQUEST_HEAD_BYTES: usize = 8 * 1024;
const REQUEST_HEAD_WAIT: Duration = Duration::from_secs(10);
const READ_BYTES: usize = 1024;
const CHUNK_BYTES: usize = 64 * 1024;
const HEAD_END: &[u8] = b"\r\n\r\n";
const LISTEN_BACKLOG: i32 = 16;
const BYTES_PER_MB: f64 = 1_000_000.0;

pub(crate) struct Portal {
    pub(crate) app: PathBuf,
    pub(crate) laptop: String,
    pub(crate) pairing_code: watch::Receiver<Option<String>>,
    pub(crate) sent: mpsc::UnboundedSender<Sent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) bytes: u64,
    pub(crate) total: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Request {
    method: String,
    path: String,
    host: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    ToPortal,
    Page,
    App,
    NotFound,
    NotAllowed,
}

pub(crate) fn listener() -> io::Result<TcpListener> {
    let count = LINK_PORTS.end() - LINK_PORTS.start() + 1;
    let mut offset = [0; 2];
    getrandom::fill(&mut offset).map_err(io::Error::other)?;
    let start = u16::from_be_bytes(offset) % count;
    let mut last_error = io::Error::from(io::ErrorKind::AddrInUse);
    for step in 0..count {
        let port = LINK_PORTS.start() + (start + step) % count;
        match listen_before_the_address_exists(SocketAddr::from((PORTAL_ADDRESS, port))) {
            Ok(listener) => return Ok(listener),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

fn listen_before_the_address_exists(address: SocketAddr) -> io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV4, socket2::Type::STREAM, Some(Protocol::TCP))?;
    socket.set_freebind_v4(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(LISTEN_BACKLOG)?;
    TcpListener::from_std(socket.into())
}

fn from_hotspot(peer: IpAddr) -> bool {
    match peer {
        IpAddr::V4(ip) => ip.octets()[..3] == [10, 42, 0] || ip.is_loopback(),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

pub(crate) async fn serve(listener: TcpListener, portal: Portal) {
    let portal = Arc::new(portal);
    let mut answering = JoinSet::new();
    loop {
        tokio::select! {
            (stream, peer) = accepted(|| listener.accept()) => {
                if from_hotspot(peer.ip()) {
                    answering.spawn(answer(stream, Arc::clone(&portal)));
                } else {
                    log::debug!("the setup page: ignored a request from {peer}");
                }
            }
            Some(_) = answering.join_next() => {}
        }
    }
}

async fn answer(mut stream: TcpStream, portal: Arc<Portal>) {
    let Ok(Some(request)) = time::timeout(REQUEST_HEAD_WAIT, read_request(&mut stream)).await
    else {
        return;
    };
    let with_body = request.method == "GET";
    let answered = match route(&request) {
        Answer::ToPortal => {
            let location = [("Location", PORTAL_URL)];
            send(&mut stream, "302 Found", &location, b"", with_body).await
        }
        Answer::Page => {
            let page = portal.page();
            let kind = [("Content-Type", PAGE_TYPE)];
            send(&mut stream, "200 OK", &kind, page.as_bytes(), with_body).await
        }
        Answer::App => send_app(&mut stream, &portal, with_body).await,
        Answer::NotFound => send(&mut stream, "404 Not Found", &[], b"", with_body).await,
        Answer::NotAllowed => {
            let allowed = [("Allow", "GET, HEAD")];
            send(&mut stream, "405 Method Not Allowed", &allowed, b"", false).await
        }
    };
    if let Err(error) = answered {
        log::debug!("the setup page: an answer was cut short: {error}");
    }
}

async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut head = Vec::new();
    let mut chunk = [0; READ_BYTES];
    while !head
        .windows(HEAD_END.len())
        .any(|window| window == HEAD_END)
    {
        if head.len() > LONGEST_REQUEST_HEAD_BYTES {
            return None;
        }
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        head.extend_from_slice(&chunk[..read]);
    }
    parse_request(&head)
}

fn parse_request(head: &[u8]) -> Option<Request> {
    let text = String::from_utf8_lossy(head);
    let mut lines = text.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.split('?').next()?.to_owned();
    let host = lines
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("host")
                .then(|| value.trim())
        })
        .unwrap_or_default();
    let host = host.split_once(':').map_or(host, |(name, _port)| name);
    Some(Request {
        method,
        path,
        host: host.to_ascii_lowercase(),
    })
}

fn route(request: &Request) -> Answer {
    if request.method != "GET" && request.method != "HEAD" {
        return Answer::NotAllowed;
    }
    if request.host != PORTAL_HOST {
        return Answer::ToPortal;
    }
    match request.path.as_str() {
        "/" => Answer::Page,
        APP_PATH => Answer::App,
        _ => Answer::NotFound,
    }
}

fn head(status: &str, fields: &[(&str, &str)], length: u64) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nCache-Control: no-store\r\n\
         Connection: close\r\n"
    );
    for (name, value) in fields {
        write!(head, "{name}: {value}\r\n").expect("writing to a String never fails");
    }
    head.push_str("\r\n");
    head.into_bytes()
}

async fn send(
    stream: &mut TcpStream,
    status: &str,
    fields: &[(&str, &str)],
    body: &[u8],
    with_body: bool,
) -> io::Result<()> {
    stream
        .write_all(&head(status, fields, body.len() as u64))
        .await?;
    if with_body {
        stream.write_all(body).await?;
    }
    stream.shutdown().await
}

async fn send_app(stream: &mut TcpStream, portal: &Portal, with_body: bool) -> io::Result<()> {
    let Ok(mut app) = File::open(&portal.app).await else {
        return send(stream, "404 Not Found", &[], b"", with_body).await;
    };
    let total = app.metadata().await?.len();
    let fields = [
        ("Content-Type", APP_TYPE),
        ("Content-Disposition", APP_DISPOSITION),
    ];
    stream.write_all(&head("200 OK", &fields, total)).await?;
    if with_body {
        send_body(stream, &mut app, total, &portal.sent).await?;
    }
    stream.shutdown().await
}

async fn send_body(
    stream: &mut TcpStream,
    app: &mut File,
    total: u64,
    sent: &mpsc::UnboundedSender<Sent>,
) -> io::Result<()> {
    let mut chunk = vec![0; CHUNK_BYTES];
    let mut bytes = 0;
    sent.send(Sent { bytes, total }).ok();
    while bytes < total {
        let read = app.read(&mut chunk).await?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        stream.write_all(&chunk[..read]).await?;
        bytes += read as u64;
        sent.send(Sent { bytes, total }).ok();
    }
    Ok(())
}

impl Portal {
    fn page(&self) -> String {
        let pairing_code = self.pairing_code.borrow().clone().unwrap_or_default();
        PAGE.replace("{{laptop}}", &html_escaped(&self.laptop))
            .replace("{{app}}", APP_PATH)
            .replace("{{app_size}}", &app_size(&self.app))
            .replace("{{pairing_link}}", &html_escaped(&pairing_code))
    }
}

fn app_size(app: &std::path::Path) -> String {
    std::fs::metadata(app).map_or_else(
        |_| String::new(),
        |found| format!("{:.1} MB", found.len() as f64 / BYTES_PER_MB),
    )
}

fn html_escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests;
