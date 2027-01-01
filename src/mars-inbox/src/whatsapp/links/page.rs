use super::meta::{absolute, metas, tidy, title_tag};
use super::picture::{jpeg, jpeg_size};
use super::{FETCH, Preview};
use crate::public_agent::public_agent;
use ureq::ResponseExt;

const PAGE_BYTES: u64 = 512 * 1024;
const PICTURE_BYTES: u64 = 10 << 20;
const AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) mars-inbox link preview";

pub(super) struct Fetched {
    pub(super) body: Vec<u8>,
    kind: String,
    pub(super) address: String,
}

pub(super) fn get(agent: &ureq::Agent, url: &str, limit: u64) -> Option<Fetched> {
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
    let address = answer.get_uri().to_string();
    let mut body = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(answer.body_mut().as_reader(), limit),
        &mut body,
    )
    .ok()?;
    Some(Fetched {
        body,
        kind,
        address,
    })
}

pub(super) fn agent() -> ureq::Agent {
    public_agent(
        ureq::Agent::config_builder()
            .timeout_global(Some(FETCH))
            .build(),
    )
}

pub(super) fn make(agent: &ureq::Agent, address: &str, written: String) -> Option<Preview> {
    let page = get(agent, address, PAGE_BYTES)?;
    if !page.kind.is_empty() && !page.kind.contains("html") {
        return None;
    }
    let html = String::from_utf8_lossy(&page.body);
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
    ]) && let Some(picture) = absolute(&page.address, &picture)
        && let Some(picture) = get(agent, &picture, PICTURE_BYTES)
    {
        preview.small = jpeg(&picture.body, 100);
        preview.large = jpeg(&picture.body, 600).and_then(|large| {
            let (w, h) = jpeg_size(&large)?;
            Some((large, w, h))
        });
    }
    Some(preview)
}
