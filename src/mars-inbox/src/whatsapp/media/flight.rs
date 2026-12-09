use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Result, anyhow, bail};
use log::warn;
use tokio::sync::watch;

use super::deliver::Ask;
use super::network::run;
use crate::lock::lock;
use crate::whatsapp::Wa;

pub(in crate::whatsapp) struct Flight {
    pub(super) partial: PathBuf,
    pub(super) checks: bool,
    pub(super) over: watch::Sender<Option<Result<String, String>>>,
    pub(super) task: Mutex<Option<tokio::task::AbortHandle>>,
}

impl Flight {
    pub(super) fn new(partial: PathBuf, checks: bool) -> Self {
        Self {
            partial,
            checks,
            over: watch::channel(None).0,
            task: Mutex::new(None),
        }
    }

    async fn landed(&self) -> Result<String> {
        let mut over = self.over.subscribe();
        loop {
            if let Some(result) = over.borrow_and_update().clone() {
                return result.map_err(|e| anyhow!(e));
            }
            if over.changed().await.is_err() {
                bail!("the fetch was dropped");
            }
        }
    }
}

fn have(wa: &Wa, chat: &str, id: &str) -> Result<Option<String>> {
    let Some((_raw, have)) = wa.store.raw(chat, id)? else {
        bail!("no such message")
    };
    Ok((!have.is_empty() && Path::new(&have).exists()).then_some(have))
}

pub(super) fn flight_key(chat: &str, id: &str) -> String {
    format!("{chat}/{id}")
}

pub(in crate::whatsapp) async fn fetch(wa: &Wa, chat: &str, id: &str, ask: Ask) -> Result<String> {
    if let Some(path) = have(wa, chat, id)? {
        return Ok(path);
    }
    let under_way = lock(&wa.fetches).get(&flight_key(chat, id)).cloned();
    match under_way {
        Some(flight) => flight.landed().await,
        None => run(wa, chat, id, None, ask).await,
    }
}

pub(in crate::whatsapp) async fn stream(
    wa: &Wa,
    chat: &str,
    id: &str,
) -> Result<(String, bool, bool)> {
    if let Some(path) = have(wa, chat, id)? {
        return Ok((path, true, true));
    }
    let under_way = lock(&wa.fetches).get(&flight_key(chat, id)).cloned();
    if let Some(flight) = under_way {
        return Ok((
            flight.partial.to_string_lossy().into_owned(),
            false,
            flight.checks,
        ));
    }
    let (owned, chat_id, message_id) = (wa.arc()?, chat.to_string(), id.to_string());
    let (started, start) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        if let Err(e) = run(&owned, &chat_id, &message_id, Some(started), Ask::Opened).await {
            warn!("fetching {message_id}: {e}");
        }
    });
    match start.await {
        Ok(flight) => {
            *lock(&flight.task) = Some(task.abort_handle());
            Ok((
                flight.partial.to_string_lossy().into_owned(),
                false,
                flight.checks,
            ))
        }
        Err(_) => match have(wa, chat, id)? {
            Some(path) => Ok((path, true, true)),
            None => bail!("couldn't fetch it"),
        },
    }
}

pub(in crate::whatsapp) fn cancel(wa: &Wa, chat: &str, id: &str) {
    let flight = lock(&wa.fetches).get(&flight_key(chat, id)).cloned();
    if let Some(task) = flight.and_then(|flight| lock(&flight.task).take()) {
        task.abort();
    }
}
