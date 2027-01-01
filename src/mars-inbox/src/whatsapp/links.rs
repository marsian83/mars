mod attach;
mod meta;
mod page;
mod picture;
mod url;

pub(super) use attach::{attach, large, shown};
pub(super) use url::first_url;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::Wa;
use crate::lock::lock;
use page::{agent, make};

const FETCH: Duration = Duration::from_secs(5);
const KEEP: Duration = Duration::from_mins(30);

#[derive(Clone, Default)]
pub(super) struct Preview {
    pub url: String,
    pub title: String,
    pub description: String,
    pub small: Option<Vec<u8>>,
    pub large: Option<(Vec<u8>, u32, u32)>,
}
#[derive(Default)]
pub(super) struct Previews(
    Mutex<HashMap<String, (Instant, Option<Preview>)>>,
    Mutex<std::collections::HashSet<String>>,
);

pub(super) async fn preview(wa: &Wa, url: &str) -> Option<Preview> {
    if let Some((at, kept)) = lock(&wa.previews.0).get(url)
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
    let made = tokio::task::spawn_blocking(move || make(&agent(), &address, written))
        .await
        .ok()
        .flatten();
    lock(&wa.previews.0).insert(url.to_string(), (Instant::now(), made.clone()));
    made
}

#[cfg(test)]
mod tests;
