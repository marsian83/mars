//! A link's preview, made here the way the phone makes one before it sends: the page's
//! title, description and picture (its og: tags, else its <title>), the picture small inside
//! the message and larger uploaded beside it (the big card a phone shows). Made once per
//! address and kept a while, so the Inbox can show it while you type (LinkPreview) and the
//! send then has it at once.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use log::warn;
use whatsapp_rust::UploadOptions;
use whatsapp_rust::download::{DownloadLimits, DownloadParams, MediaType};
use whatsapp_rust::prelude::*;

use super::Wa;
use super::media::{file_name, keep_thumb};
use crate::store::Shown;

const FETCH: Duration = Duration::from_secs(5);
const KEEP: Duration = Duration::from_secs(30 * 60);
const PAGE_BYTES: u64 = 512 * 1024; // the head is near the start; nobody needs the rest
const PICTURE_BYTES: u64 = 10 << 20; // (a page's picture is often a large PNG)
const AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) mars-inbox link preview";

#[derive(Clone, Default)]
pub struct Preview {
    /// The address as it is written in the text (what the phone underlines).
    pub url: String,
    pub title: String,
    pub description: String,
    /// The small picture inside the message (~100 px JPEG), and the larger one (~600 px)
    /// with its size, for the big card.
    pub small: Option<Vec<u8>>,
    pub large: Option<(Vec<u8>, u32, u32)>,
}

/// Previews made lately, by address (None: the page had none, or didn't answer); and the
/// large pictures of previews that came, being fetched now (by file).
#[derive(Default)]
pub struct Previews(
    Mutex<HashMap<String, (Instant, Option<Preview>)>>,
    Mutex<std::collections::HashSet<String>>,
);

/// The first web address in a text, as written there.
pub fn first_url(text: &str) -> Option<&str> {
    let start = ["https://", "http://", "www."]
        .iter()
        .filter_map(|p| find_word_start(text, p))
        .min()?;
    let rest = &text[start..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let url =
        rest[..end].trim_end_matches(['.', ',', '!', '?', ':', ';', ')', ']', '}', '\'', '"', '>']);
    (url.len() > 8 && url.contains('.')).then_some(url)
}

fn find_word_start(text: &str, prefix: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(prefix) {
        let at = from + i;
        if at == 0
            || !text[..at]
                .chars()
                .last()
                .is_some_and(|c| c.is_alphanumeric())
        {
            return Some(at);
        }
        from = at + prefix.len();
    }
    None
}

/// The preview of `url`, made now or kept from a little while ago.
pub async fn preview(wa: &Wa, url: &str) -> Option<Preview> {
    if let Some((at, kept)) = wa.previews.0.lock().unwrap().get(url)
        && at.elapsed() < KEEP
    {
        return kept.clone();
    }
    let address = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let written = url.to_string();
    let made = tokio::task::spawn_blocking(move || make(&address, written))
        .await
        .ok()
        .flatten();
    wa.previews
        .0
        .lock()
        .unwrap()
        .insert(url.to_string(), (Instant::now(), made.clone()));
    made
}

fn get(url: &str, limit: u64) -> Option<(Vec<u8>, String)> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(FETCH))
        .build()
        .new_agent();
    let mut answer = agent
        .get(url)
        .header("User-Agent", AGENT)
        .header("Accept-Language", "en")
        .call()
        .ok()?;
    let kind = answer
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    // (only the start: a limit on the whole body would refuse a long page outright)
    let mut body = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(answer.body_mut().as_reader(), limit),
        &mut body,
    )
    .ok()?;
    Some((body, kind))
}

fn make(address: &str, written: String) -> Option<Preview> {
    let (page, kind) = get(address, PAGE_BYTES)?;
    if !kind.is_empty() && !kind.contains("html") {
        return None;
    }
    let html = String::from_utf8_lossy(&page);
    let metas = metas(&html);
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| metas.get(*k).filter(|v| !v.trim().is_empty()).cloned())
    };
    let title = pick(&["og:title", "twitter:title"]).or_else(|| title_tag(&html))?;
    let description =
        pick(&["og:description", "twitter:description", "description"]).unwrap_or_default();
    let mut preview = Preview {
        url: written,
        title: tidy(&title, 200),
        description: tidy(&description, 300),
        ..Preview::default()
    };
    if let Some(picture) = pick(&[
        "og:image:secure_url",
        "og:image",
        "twitter:image",
        "twitter:image:src",
    ]) {
        let picture = absolute(address, &picture);
        if let Some((bytes, _)) = get(&picture, PICTURE_BYTES) {
            preview.small = jpeg(&bytes, 100);
            preview.large = jpeg(&bytes, 600).and_then(|large| {
                let (w, h) = jpeg_size(&large)?;
                Some((large, w, h))
            });
        }
    }
    Some(preview)
}

/// A picture as a JPEG `across` px wide at most (ffmpeg, as for photos sent).
fn jpeg(bytes: &[u8], across: u32) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-i", "pipe:0", "-frames:v", "1", "-vf"])
        .arg(format!("scale='min({across},iw)':-2"))
        .args(["-f", "image2", "-c:v", "mjpeg", "-q:v", "5", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = bytes.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output().ok()?;
    let _ = feeder.join();
    out.stdout.starts_with(b"\xFF\xD8").then_some(out.stdout)
}

/// A JPEG's width and height, from its first frame header.
fn jpeg_size(jpeg: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < jpeg.len() {
        if jpeg[i] != 0xFF {
            return None;
        }
        let marker = jpeg[i + 1];
        let length = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        if (0xC0..=0xC3).contains(&marker) {
            let h = u16::from_be_bytes([jpeg[i + 5], jpeg[i + 6]]) as u32;
            let w = u16::from_be_bytes([jpeg[i + 7], jpeg[i + 8]]) as u32;
            return Some((w, h));
        }
        i += 2 + length;
    }
    None
}

fn absolute(page: &str, picture: &str) -> String {
    if picture.starts_with("http://") || picture.starts_with("https://") {
        return picture.to_string();
    }
    let scheme = page.split("://").next().unwrap_or("https");
    if let Some(rest) = picture.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let after = page.split_once("://").map_or(page, |(_, rest)| rest);
    let host = after.split('/').next().unwrap_or(after);
    if picture.starts_with('/') {
        format!("{scheme}://{host}{picture}")
    } else {
        format!("{scheme}://{host}/{picture}")
    }
}

fn tidy(text: &str, most: usize) -> String {
    // (no NULs: D-Bus strings can't hold them)
    let text = text
        .replace('\0', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}

/// The page's <meta> tags, as (property or name, lowercased) -> content.
fn metas(html: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let lower = html.to_ascii_lowercase();
    let head = &lower[..lower.find("</head").unwrap_or(lower.len())];
    let mut from = 0;
    while let Some(i) = head[from..].find("<meta") {
        let start = from + i;
        let Some(end) = head[start..].find('>') else {
            break;
        };
        let attrs = attributes(&html[start + 5..start + end]);
        let key = attrs
            .get("property")
            .or_else(|| attrs.get("name"))
            .map(|k| k.to_ascii_lowercase());
        if let (Some(key), Some(content)) = (key, attrs.get("content")) {
            out.entry(key).or_insert_with(|| content.clone());
        }
        from = start + end;
    }
    out
}

/// A tag's attributes (name="value", name='value' or name=value), values unescaped.
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if name.is_empty() {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
            let quote = b[i];
            let start = i + 1;
            let end = tag[start..]
                .find(quote as char)
                .map_or(tag.len(), |e| start + e);
            i = end + 1;
            &tag[start..end.min(tag.len())]
        } else {
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            &tag[start..i]
        };
        if !name.is_empty() {
            out.insert(name, unescape(value));
        }
    }
    out
}

fn title_tag(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let end = open_end + lower[open_end..].find("</title")?;
    Some(unescape(html[open_end..end].trim())).filter(|t| !t.is_empty())
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The preview, put into a text message about to be sent (its large picture uploaded first;
/// without it the small one alone still makes a card).
pub async fn attach(client: &Client, message: &mut wa::Message, preview: &Preview) -> Result<()> {
    let base_text = message.text_content().unwrap_or_default().to_string();
    let mut text = message
        .extended_text_message
        .as_option()
        .cloned()
        .unwrap_or_else(|| {
            let mut text = wa::message::ExtendedTextMessage::default();
            text.text = Some(base_text);
            text
        });
    text.matched_text = Some(preview.url.clone());
    text.title = Some(preview.title.clone());
    text.description = Some(preview.description.clone()).filter(|d| !d.is_empty());
    text.preview_type = Some(wa::message::extended_text_message::PreviewType::NONE);
    text.jpeg_thumbnail = preview.small.clone();
    if let Some((large, width, height)) = &preview.large {
        let upload = client.upload(
            large.clone(),
            MediaType::LinkThumbnail,
            UploadOptions::default(),
        );
        match tokio::time::timeout(FETCH * 2, upload)
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("timed out")))
        {
            Ok(up) => {
                text.thumbnail_direct_path = Some(up.direct_path);
                text.thumbnail_sha256 = Some(up.file_sha256.to_vec());
                text.thumbnail_enc_sha256 = Some(up.file_enc_sha256.to_vec());
                text.media_key = Some(up.media_key.to_vec());
                text.media_key_timestamp = Some(up.media_key_timestamp);
                text.thumbnail_width = Some(*width);
                text.thumbnail_height = Some(*height);
            }
            Err(e) => warn!("a link preview's picture: {e}"),
        }
    }
    message.conversation = None;
    message.extended_text_message = whatsapp_rust::buffa::MessageField::some(text);
    Ok(())
}

/// A preview's large picture (the big card a phone shows) as a file, with its size; if it
/// isn't here yet, starts fetching it (the message is told again once it is) and says None.
pub fn large(
    wa: &Wa,
    chat: &str,
    id: &str,
    text: &wa::message::ExtendedTextMessage,
) -> Option<(String, u32, u32)> {
    let (Some(path), Some(key), Some(sha), Some(enc)) = (
        text.thumbnail_direct_path.clone(),
        text.media_key.clone(),
        text.thumbnail_sha256.clone(),
        text.thumbnail_enc_sha256.clone(),
    ) else {
        return None;
    };
    let size = (
        text.thumbnail_width.unwrap_or(0),
        text.thumbnail_height.unwrap_or(0),
    );
    let file = wa
        .media
        .join(file_name(chat))
        .join(format!("{}.link.jpg", file_name(id)));
    if file.exists() {
        return Some((file.to_string_lossy().into_owned(), size.0, size.1));
    }
    let key_of = file.to_string_lossy().into_owned();
    if !wa.previews.1.lock().unwrap().insert(key_of.clone()) {
        return None; // (being fetched)
    }
    let (Ok(wa), chat, id) = (wa.arc(), chat.to_string(), id.to_string()) else {
        return None;
    };
    tokio::spawn(async move {
        let fetched = async {
            let client = wa.client()?;
            let params =
                DownloadParams::encrypted(path, &key, &sha, &enc, 0, MediaType::LinkThumbnail)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            let bytes = tokio::time::timeout(
                FETCH * 3,
                client.download(&params, DownloadLimits::default()),
            )
            .await
            .map_err(|_| anyhow::anyhow!("timed out"))?
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(&wa.media));
            std::fs::write(&file, bytes)?;
            anyhow::Ok(())
        }
        .await;
        match fetched {
            Ok(()) => {
                if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(&chat, &id)) {
                    bus.message(&chat, shown).await;
                }
            }
            Err(e) => warn!("a link preview's large picture: {e}"),
        }
        // (a failed one may be tried again later; a fetched one is a file now)
        wa.previews.1.lock().unwrap().remove(&key_of);
    });
    None
}

/// What the Inbox shows of a preview while you type (its picture as a file).
pub fn shown(wa: &Wa, preview: &Preview) -> Shown {
    let mut shown = Shown {
        kind: "text".to_string(),
        url: preview.url.clone(),
        title: preview.title.clone(),
        description: preview.description.clone(),
        ..Shown::default()
    };
    if let Some(small) = preview
        .large
        .as_ref()
        .map(|(l, _, _)| l.as_slice())
        .or(preview.small.as_deref())
    {
        shown.thumb = keep_thumb(
            wa,
            "previews",
            &format!("{:x}", fxhash(&preview.url)),
            small,
        );
    }
    shown
}

fn fxhash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

#[cfg(test)]
mod tests {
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
}
