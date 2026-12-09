use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use whatsapp_rust::Client;
use whatsapp_rust::download::DownloadLimits;
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::cache::{file_name, poster_path};
use super::deliver::{Ask, Courier, Missed, Wanted, deliver, file_is_gone};
use super::downloadable::{downloadable, sidecar_of};
use super::flight::{Flight, flight_key};
use super::looked::make_poster;
use super::reupload::reuploaded;
use crate::bus::Bus;
use crate::lock::lock;
use crate::whatsapp::{Wa, stream};

const MAX_BYTES: u64 = 200 * 1024 * 1024;
const CHECKED_EVERY: Duration = Duration::from_millis(100);
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

struct Network<'a> {
    wa: &'a Wa,
    client: &'a Client,
    chat: &'a str,
    id: &'a str,
    partial: PathBuf,
    path: PathBuf,
    ext: String,
    size: u64,
    flight: Arc<Flight>,
    key: String,
    told: AtomicBool,
}

pub(super) async fn run(
    wa: &Wa,
    chat: &str,
    id: &str,
    started: Option<tokio::sync::oneshot::Sender<Arc<Flight>>>,
    ask: Ask,
) -> Result<String> {
    let Some((raw, _)) = wa.store.raw(chat, id)? else {
        bail!("no such message")
    };
    let raw = raw.ok_or_else(|| anyhow!("this message has nothing to fetch"))?;
    let message = codec::message_decode(&raw).map_err(|e| anyhow!("stored message: {e}"))?;
    let Some((_, ext, size)) = downloadable(&message) else {
        bail!("this message has nothing to fetch")
    };
    if size > MAX_BYTES {
        bail!("too big to fetch here ({} MB)", size / (1024 * 1024));
    }
    let dir = wa.media.join(file_name(chat));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.{ext}", file_name(id)));
    let client = wa.client()?;
    let partial = path.with_extension(format!("{ext}.part"));
    let flight = Arc::new(Flight::new(partial.clone(), sidecar_of(&message).is_some()));
    let key = flight_key(chat, id);
    lock(&wa.fetches).insert(key.clone(), Arc::clone(&flight));
    if let Some(started) = started {
        started.send(Arc::clone(&flight)).ok();
    }
    let courier = Network {
        wa,
        client,
        chat,
        id,
        partial,
        path,
        ext,
        size,
        flight,
        key,
        told: AtomicBool::new(false),
    };
    deliver(&wa.store, &Wanted { chat, id, ask }, message, &courier).await
}

impl Drop for Network<'_> {
    fn drop(&mut self) {
        if self.told.load(Ordering::Relaxed) {
            return;
        }
        self.discard();
        lock(&self.wa.fetches).remove(&self.key);
        self.flight
            .over
            .send_replace(Some(Err("stopped".to_string())));
        let Ok(wa) = self.wa.arc() else { return };
        let (chat, id) = (self.chat.to_string(), self.id.to_string());
        tokio::spawn(async move {
            if let Some(bus) = wa.bus() {
                bus.progress(&chat, &id, 0, 0).await;
            }
        });
    }
}

impl Courier for Network<'_> {
    async fn transfer(&self, message: &wa::Message) -> Result<(), Missed> {
        self.download(message).await
    }

    async fn resend(&self, message: &wa::Message) -> Option<wa::Message> {
        reuploaded(self.wa, self.client, self.chat, self.id, message).await
    }

    async fn finish(&self) -> Result<String> {
        self.land().await
    }

    fn discard(&self) {
        std::fs::remove_file(&self.partial).ok();
    }

    async fn tell(&self, landed: &Result<String>) {
        let (wa, chat, id) = (self.wa, self.chat, self.id);
        self.told.store(true, Ordering::Relaxed);
        lock(&wa.fetches).remove(&self.key);
        let over = match landed {
            Ok(path) => Ok(path.clone()),
            Err(e) => Err(e.to_string()),
        };
        self.flight.over.send_replace(Some(over));
        let Some(bus) = wa.bus() else { return };
        match landed {
            Ok(_) => {
                bus.checked(chat, id, self.size).await;
                if let Ok(Some(shown)) = wa.store.message(chat, id) {
                    bus.message(chat, shown).await;
                }
            }
            Err(_) => bus.progress(chat, id, 0, 0).await,
        }
    }
}

struct Reporter<'a> {
    chat: &'a str,
    id: &'a str,
    size: u64,
    said: u64,
    when: Instant,
    checked: u64,
    checked_when: Instant,
}

impl<'a> Reporter<'a> {
    fn new(chat: &'a str, id: &'a str, size: u64) -> Self {
        Self {
            chat,
            id,
            size,
            said: 0,
            when: Instant::now(),
            checked: 0,
            checked_when: Instant::now(),
        }
    }

    async fn report(&mut self, bus: &Bus, got: stream::Got) {
        let (chat, id, size) = (self.chat, self.id, self.size);
        if got.checked > self.checked
            && (self.checked == 0 || self.checked_when.elapsed() >= CHECKED_EVERY)
        {
            (self.checked, self.checked_when) = (got.checked, Instant::now());
            bus.checked(chat, id, self.checked).await;
        }
        if got.written.saturating_sub(self.said) * 100 >= size.max(1)
            && self.when.elapsed() >= PROGRESS_EVERY
        {
            (self.said, self.when) = (got.written, Instant::now());
            bus.progress(chat, id, got.written, size).await;
        }
    }
}

impl Network<'_> {
    async fn download(&self, message: &wa::Message) -> Result<(), Missed> {
        let (part, _, _) = downloadable(message).ok_or_else(|| anyhow!("nothing to fetch"))?;
        let (writer, mut told) = stream::Checked::create(&self.partial, sidecar_of(message))?;
        let bus = self.wa.bus();
        let download = self
            .client
            .download_to_writer(part, writer, DownloadLimits::default());
        tokio::pin!(download);
        let mut reporter = Reporter::new(self.chat, self.id, self.size);
        let fetched = loop {
            tokio::select! {
                fetched = &mut download => break fetched,
                heard = told.changed() => {
                    if heard.is_err() {
                        break (&mut download).await;
                    }
                    let got = *told.borrow_and_update();
                    let Some(bus) = bus.as_ref() else { continue };
                    reporter.report(bus, got).await;
                }
            }
        };
        fetched.map(|_| ()).map_err(|e| Missed {
            gone: file_is_gone(&e),
            why: anyhow!("{e}"),
        })
    }

    async fn land(&self) -> Result<String> {
        std::fs::rename(&self.partial, &self.path)?;
        if self.ext == "mp4" {
            make_poster(self.path.clone(), poster_path(self.wa, self.chat, self.id)).await;
        }
        let path = self.path.to_string_lossy().into_owned();
        self.wa.store.set_media(self.chat, self.id, &path)?;
        Ok(path)
    }
}
