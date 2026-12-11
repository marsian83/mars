mod app_update;
mod downloads;
pub(crate) mod words;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_files::FileInfo;
use mars_link_files::Outcome;
use mars_link_files::Refusal;
use mars_link_files::TransferEvent;
use mars_link_files::TransferId;
use mars_link_files::Transfers;
use mars_link_files::mime_for;
use mars_link_proto::PublicKey;
use tokio::sync::mpsc;
use zbus::Connection;
use zbus::object_server::SignalEmitter;

use self::app_update::AppBuild;
use self::app_update::AppUpdates;
use self::app_update::Retry;
use self::app_update::UpdateEnded;
use self::downloads::DownloadSinks;
use self::downloads::PathSources;
use crate::bus::LinkService;
use crate::bus::OBJECT_PATH;
use crate::clipboard::Clipboard;
use crate::clipboard::PictureOffer;
use crate::desktop_notice::Note;
use crate::desktop_notice::Notifier;
use crate::devices::Devices;
use crate::devices::device_name;

const NOTE_AFTER: Duration = Duration::from_secs(2);
const NOTE_EVERY: Duration = Duration::from_secs(2);
const RETRY_AFTER: Duration = Duration::from_secs(5);

pub(crate) const SENDING: &str = "sending";
pub(crate) const RECEIVING: &str = "receiving";
pub(crate) const DONE: &str = "done";
pub(crate) const CANCELED: &str = "canceled";
pub(crate) const REFUSED: &str = "refused";
pub(crate) const FAILED: &str = "failed";

pub(crate) type TransferRow = (u64, String, bool, String, u64, u64, String);

#[derive(Debug, thiserror::Error)]
pub(crate) enum SendRefused {
    #[error("not a device key: {0}")]
    NotADevice(String),
    #[error("no paired device has that key")]
    NotPaired,
    #[error("{0} isn't linked right now")]
    NotLinked(String),
    #[error("nothing to send")]
    Nothing,
    #[error("{0} isn't a file")]
    NotAFile(String),
    #[error("can't read {0}: {1}")]
    Unreadable(String, std::io::Error),
    #[error("mars-link is stopping")]
    Stopping,
}

#[derive(Clone)]
pub(crate) struct FileTransfers {
    transfers: Transfers,
    node: NodeHandle,
    jobs: Arc<Mutex<HashMap<TransferId, Job>>>,
    updates: AppUpdates,
}

struct Job {
    peer: PublicKey,
    device: String,
    sending: bool,
    files: Vec<FileInfo>,
    saved: Vec<String>,
    folder: Option<PathBuf>,
    started: Instant,
    note: Option<u32>,
    noted_at: Option<Instant>,
    done: u64,
    total: u64,
}

impl FileTransfers {
    pub(crate) fn new(
        node: NodeHandle,
        devices: &Devices,
    ) -> (Self, mpsc::UnboundedReceiver<TransferEvent>) {
        let (transfers, events) = Transfers::new(node.clone());
        let files = Self {
            transfers,
            node,
            jobs: Arc::default(),
            updates: AppUpdates::new(crate::setup::app_path(), devices),
        };
        (files, events)
    }

    pub(crate) fn on_message(&self, peer: PublicKey, message: &[u8]) -> bool {
        self.transfers.on_message(peer, message)
    }

    pub(crate) fn transfers(&self) -> Transfers {
        self.transfers.clone()
    }

    pub(crate) async fn send(
        &self,
        device: &str,
        paths: Vec<String>,
    ) -> Result<TransferId, SendRefused> {
        let peer: PublicKey = device
            .parse()
            .map_err(|_| SendRefused::NotADevice(device.to_owned()))?;
        let view = self
            .node
            .device(device)
            .await
            .map_err(|_| SendRefused::Stopping)?
            .ok_or(SendRefused::NotPaired)?;
        if !view.is_linked() {
            return Err(SendRefused::NotLinked(view.name));
        }
        if paths.is_empty() {
            return Err(SendRefused::Nothing);
        }
        let (files, paths) = described(paths)?;
        let total = files.iter().map(|file| file.size).sum();
        let job = Job {
            peer,
            device: view.name,
            sending: true,
            files: files.clone(),
            saved: Vec::new(),
            folder: None,
            started: Instant::now(),
            note: None,
            noted_at: None,
            done: 0,
            total,
        };
        let mut jobs = self.jobs();
        let transfer = self
            .transfers
            .send(peer, files, Box::new(PathSources(paths)));
        jobs.insert(transfer, job);
        Ok(transfer)
    }

    pub(crate) fn offer_app_update(&self, peer: PublicKey, on_device: Option<u64>) {
        let updates = self.updates.clone();
        let transfers = self.transfers.clone();
        tokio::spawn(async move { updates.offer(&transfers, peer, on_device).await });
    }

    pub(crate) async fn check_app_update(
        &self,
        peer: PublicKey,
        on_device: Option<u64>,
    ) -> Option<AppBuild> {
        self.updates.check(&self.transfers, peer, on_device).await
    }

    fn retry_app_update(&self, retry: Retry) {
        let files = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RETRY_AFTER).await;
            let linked = files
                .node
                .device(&retry.peer.to_string())
                .await
                .is_ok_and(|device| device.is_some_and(|device| device.is_linked()));
            if linked {
                files
                    .updates
                    .offer(&files.transfers, retry.peer, Some(retry.on_device))
                    .await;
            }
        });
    }

    pub(crate) fn cancel(&self, transfer: u64) -> bool {
        self.transfers.cancel(TransferId(transfer))
    }

    pub(crate) fn rows(&self) -> Vec<TransferRow> {
        self.jobs()
            .iter()
            .map(|(transfer, job)| {
                let state = if job.sending { SENDING } else { RECEIVING };
                row(*transfer, job, state, String::new())
            })
            .collect()
    }

    pub(crate) async fn follow(
        self,
        bus: Connection,
        notifier: Notifier,
        mut events: mpsc::UnboundedReceiver<TransferEvent>,
        clipboard: Option<Clipboard>,
    ) {
        let emitter = SignalEmitter::new(&bus, OBJECT_PATH).expect("the object path is valid");
        while let Some(event) = events.recv().await {
            let changed = self.on_event(event, clipboard.as_ref(), &notifier).await;
            if let Some(row) = changed
                && let Err(error) = LinkService::transfer_changed(&emitter, &row).await
            {
                log::debug!("a D-Bus signal was not sent: {error}");
            }
        }
    }

    async fn on_event(
        &self,
        event: TransferEvent,
        clipboard: Option<&Clipboard>,
        notifier: &Notifier,
    ) -> Option<TransferRow> {
        match event {
            TransferEvent::Offered {
                transfer,
                peer,
                app: Some(_),
                ..
            } => {
                if self.transfers.refuse(transfer, Refusal::Declined) {
                    log::info!("refused an app update from {peer}: laptops don't take them");
                }
                None
            }
            TransferEvent::Offered {
                transfer,
                peer,
                files,
                clipboard: Some(copy),
                ..
            } => {
                let offer = PictureOffer {
                    transfer,
                    peer,
                    files,
                    copy,
                };
                self.picture_offered(clipboard, offer);
                None
            }
            TransferEvent::Offered {
                transfer,
                peer,
                files,
                app: None,
                clipboard: None,
            } => self.offered(transfer, peer, files, notifier).await,
            TransferEvent::Progress {
                transfer,
                done,
                total,
            } => self.progressed(transfer, done, total, notifier).await,
            TransferEvent::Saved {
                transfer, location, ..
            } => {
                if let Some(job) = self.jobs().get_mut(&transfer) {
                    job.saved.push(location);
                }
                None
            }
            TransferEvent::Ended { transfer, outcome } => {
                self.on_ended(transfer, outcome, clipboard, notifier).await
            }
        }
    }

    fn picture_offered(&self, clipboard: Option<&Clipboard>, offer: PictureOffer) {
        match clipboard {
            Some(clipboard) => clipboard.offered(offer),
            None => {
                if self.transfers.refuse(offer.transfer, Refusal::Declined) {
                    log::info!("refused a copied picture from {}: no clipboard", offer.peer);
                }
            }
        }
    }

    async fn on_ended(
        &self,
        transfer: TransferId,
        outcome: Outcome,
        clipboard: Option<&Clipboard>,
        notifier: &Notifier,
    ) -> Option<TransferRow> {
        if clipboard.is_some_and(|clipboard| clipboard.ended(transfer, outcome)) {
            return None;
        }
        match self.updates.ended(transfer, outcome) {
            UpdateEnded::NotAnUpdate => self.ended(transfer, outcome, notifier).await,
            UpdateEnded::Over => None,
            UpdateEnded::Retry(retry) => {
                self.retry_app_update(retry);
                None
            }
        }
    }

    async fn offered(
        &self,
        transfer: TransferId,
        peer: PublicKey,
        files: Vec<FileInfo>,
        notifier: &Notifier,
    ) -> Option<TransferRow> {
        let device = device_name(&self.node, peer).await;
        let total: u64 = files.iter().map(|file| file.size).sum();
        let Some(folder) = downloads::folder() else {
            if self.transfers.refuse(transfer, Refusal::Declined) {
                log::warn!("refused files from {peer}: no downloads folder (HOME isn't set)");
            }
            return None;
        };
        if let Err(free) = downloads::room_for(&folder, total) {
            log::info!("refused {total} bytes from {peer}: {free} bytes free");
            if self.transfers.refuse(transfer, Refusal::NoSpace { free }) {
                let summary = words::couldnt_receive(&files, &device);
                let body = words::no_room_here(free, total);
                notifier
                    .show(Note {
                        replaces: None,
                        summary: &summary,
                        body: &body,
                        progress: None,
                        opens: None,
                    })
                    .await;
            }
            return None;
        }
        let sinks = DownloadSinks::new(folder.clone(), transfer, &files);
        let job = Job {
            peer,
            device,
            sending: false,
            files,
            saved: Vec::new(),
            folder: Some(folder),
            started: Instant::now(),
            note: None,
            noted_at: None,
            done: 0,
            total,
        };
        let row = row(transfer, &job, RECEIVING, String::new());
        let mut jobs = self.jobs();
        if !self.transfers.accept(transfer, Box::new(sinks)) {
            return None;
        }
        jobs.insert(transfer, job);
        Some(row)
    }

    async fn progressed(
        &self,
        transfer: TransferId,
        done: u64,
        total: u64,
        notifier: &Notifier,
    ) -> Option<TransferRow> {
        let (row, note) = {
            let mut jobs = self.jobs();
            let job = jobs.get_mut(&transfer)?;
            job.done = done;
            job.total = total;
            let state = if job.sending { SENDING } else { RECEIVING };
            let due = job.started.elapsed() >= NOTE_AFTER
                && job.noted_at.is_none_or(|at| at.elapsed() >= NOTE_EVERY)
                && done < total;
            if due {
                job.noted_at = Some(Instant::now());
            }
            let note = due.then(|| (job.note, words::progress(job), words::amount(done, total)));
            (row(transfer, job, state, String::new()), note)
        };
        if let Some((replaces, summary, body)) = note {
            let percent = u8::try_from(done.saturating_mul(100) / total.max(1)).unwrap_or(100);
            let id = notifier
                .show(Note {
                    replaces,
                    summary: &summary,
                    body: &body,
                    progress: Some(percent),
                    opens: None,
                })
                .await;
            if let Some(job) = self.jobs().get_mut(&transfer) {
                job.note = id.or(job.note);
            }
        }
        Some(row)
    }

    async fn ended(
        &self,
        transfer: TransferId,
        outcome: Outcome,
        notifier: &Notifier,
    ) -> Option<TransferRow> {
        let mut job = self.jobs().remove(&transfer)?;
        if outcome == Outcome::Done {
            job.done = job.total;
        }
        let (state, ending) = words::ending(&job, outcome);
        let detail = ending.detail.clone();
        match ending.summary {
            Some(summary) => {
                notifier
                    .show(Note {
                        replaces: job.note,
                        summary: &summary,
                        body: &ending.body,
                        progress: None,
                        opens: ending.opens.map(PathBuf::into_os_string),
                    })
                    .await;
            }
            None => {
                if let Some(id) = job.note {
                    notifier.close(id).await;
                }
            }
        }
        Some(row(transfer, &job, state, detail))
    }

    fn jobs(&self) -> MutexGuard<'_, HashMap<TransferId, Job>> {
        lock(&self.jobs)
    }
}

fn row(transfer: TransferId, job: &Job, state: &str, detail: String) -> TransferRow {
    (
        transfer.0,
        job.peer.to_string(),
        job.sending,
        state.to_owned(),
        job.done,
        job.total,
        detail,
    )
}

fn described(paths: Vec<String>) -> Result<(Vec<FileInfo>, Vec<PathBuf>), SendRefused> {
    let mut files = Vec::with_capacity(paths.len());
    let mut opened = Vec::with_capacity(paths.len());
    for path in paths {
        let path = PathBuf::from(path);
        let shown = path.display().to_string();
        let metadata =
            fs::metadata(&path).map_err(|error| SendRefused::Unreadable(shown.clone(), error))?;
        if !metadata.is_file() || !path.is_absolute() {
            return Err(SendRefused::NotAFile(shown));
        }
        let name = file_name(&path);
        files.push(FileInfo {
            mime: mime_for(&name).to_owned(),
            name,
            size: metadata.len(),
        });
        opened.push(path);
    }
    Ok((files, opened))
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "file".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}
