use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::SystemTime;

use mars_link_core::DeviceView;
use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_pointer::Display;
use mars_link_pointer::Screen;
use mars_link_proto::PublicKey;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::device_info::DeviceInfoRow;
use crate::device_info::Info;
use crate::faces;
use crate::faces::Face;
use crate::faces::FaceRow;
use crate::faces::face_of;
use crate::pairing_request::Asker;
use crate::state_files::read_json;
use crate::state_files::write_private_json;

const KEPT_FILE: &str = "devices.json";
const UNKNOWN_DEVICE: &str = "A device";
const INCOMING: &str = "incomingCapabilities";
const CONTROLS: [(&str, &str); 4] = [
    ("sound", mars_link_audio::packets::SPEAKER),
    ("microphone", mars_link_audio::packets::MICROPHONE),
    ("webcam", mars_link_camera::packets::START),
    ("extend", mars_link_display::packets::START),
];

type Hook = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    face: Face,
    #[serde(default)]
    display: Option<Value>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    android: Option<String>,
    #[serde(default)]
    last_linked: Option<u64>,
    #[serde(default)]
    asks_before_links: bool,
}

#[derive(Default)]
struct Record {
    kept: Kept,
    screen: Option<Screen>,
    info: Info,
    capabilities: Option<HashSet<String>>,
}

impl Record {
    fn from_kept(kept: Kept) -> Self {
        let info = Info::kept(kept.model.clone(), kept.android.clone());
        let screen = kept
            .display
            .as_ref()
            .and_then(|body| Screen::deserialize(body).ok());
        Self {
            kept,
            screen,
            info,
            capabilities: None,
        }
    }

    fn unable(&self) -> Vec<String> {
        let Some(capabilities) = &self.capabilities else {
            return Vec::new();
        };
        CONTROLS
            .iter()
            .filter(|(_, kind)| !capabilities.contains(*kind))
            .map(|(control, _)| (*control).to_owned())
            .collect()
    }
}

#[derive(Default)]
struct Book {
    records: HashMap<String, Record>,
    linked: HashSet<String>,
    described: Option<(String, Kept)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DisplayTold {
    pub(crate) display: Display,
    pub(crate) changed: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Synced {
    pub(crate) info_changed: Vec<String>,
    pub(crate) forgotten: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct Devices {
    file: PathBuf,
    book: Arc<Mutex<Book>>,
    hooks: Arc<Mutex<Vec<Hook>>>,
}

impl Devices {
    pub(crate) fn load(state_dir: &Path) -> Self {
        let file = state_dir.join(KEPT_FILE);
        let kept: Option<HashMap<String, Kept>> = read_json(&file).unwrap_or_else(|error| {
            log::warn!("devices: {KEPT_FILE} could not be read: {error}");
            None
        });
        let migrating = kept.is_none();
        let kept = kept.unwrap_or_else(|| {
            faces::told_before(state_dir)
                .into_iter()
                .map(|(key, face)| {
                    let kept = Kept {
                        face,
                        ..Kept::default()
                    };
                    (key, kept)
                })
                .collect()
        });
        let records = kept
            .into_iter()
            .map(|(key, kept)| (key, Record::from_kept(kept)))
            .collect();
        let devices = Self {
            file,
            book: Arc::new(Mutex::new(Book {
                records,
                ..Book::default()
            })),
            hooks: Arc::default(),
        };
        if migrating {
            devices.save(&lock(&devices.book));
        }
        faces::drop_old_folder(state_dir);
        devices
    }

    pub(crate) fn on_forget(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        lock(&self.hooks).push(Arc::new(hook));
    }

    pub(crate) fn sync(&self, views: &[DeviceView]) -> Synced {
        let mut synced = Synced::default();
        {
            let mut book = lock(&self.book);
            let paired: HashSet<&str> = views.iter().map(|view| view.key.as_str()).collect();
            if let Some((key, kept)) = book.described.take() {
                if paired.contains(key.as_str()) && !book.records.contains_key(&key) {
                    book.records.insert(key, Record::from_kept(kept));
                    self.save(&book);
                } else if !paired.contains(key.as_str()) {
                    book.described = Some((key, kept));
                }
            }
            synced.forgotten = book
                .records
                .keys()
                .filter(|key| !paired.contains(key.as_str()))
                .cloned()
                .collect();
            let linked: HashSet<String> = views
                .iter()
                .filter(|view| view.is_linked())
                .map(|view| view.key.clone())
                .collect();
            let turned: Vec<(String, bool)> = linked
                .symmetric_difference(&book.linked)
                .map(|key| (key.clone(), linked.contains(key)))
                .collect();
            book.linked = linked;
            synced.info_changed = linking_turned(&mut book, &turned);
            if !turned.is_empty() {
                self.save(&book);
            }
        }
        for key in &synced.forgotten {
            self.forget(key);
        }
        synced
    }

    pub(crate) fn forget(&self, device: &str) {
        {
            let mut book = lock(&self.book);
            book.linked.remove(device);
            if book
                .described
                .as_ref()
                .is_some_and(|(key, _)| key == device)
            {
                book.described = None;
            }
            if book.records.remove(device).is_some() {
                self.save(&book);
            }
        }
        let hooks: Vec<Hook> = lock(&self.hooks).clone();
        for hook in hooks {
            hook(device);
        }
    }

    pub(crate) fn described(&self, device: &str, asker: &Asker) {
        let kept = Kept {
            display: asker.display.clone(),
            model: (!asker.model.is_empty()).then(|| asker.model.clone()),
            ..Kept::default()
        };
        lock(&self.book).described = Some((device.to_owned(), kept));
    }

    pub(crate) fn capabilities_told(&self, device: &str, body: &Value) -> bool {
        let capabilities = body
            .get(INCOMING)
            .and_then(Value::as_array)
            .map(|kinds| {
                kinds
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let mut book = lock(&self.book);
        let record = book.records.entry(device.to_owned()).or_default();
        let unable = record.unable();
        record.capabilities = Some(capabilities);
        record.unable() != unable
    }

    pub(crate) fn supports(&self, device: &str, kind: &str) -> bool {
        lock(&self.book)
            .records
            .get(device)
            .and_then(|record| record.capabilities.as_ref())
            .is_some_and(|capabilities| capabilities.contains(kind))
    }

    pub(crate) fn info_told(&self, device: &str, body: &Value) -> bool {
        let Some(info) = Info::read(body) else {
            log::debug!("{device} sent device info that doesn't add up");
            return false;
        };
        let mut book = lock(&self.book);
        let record = book.records.entry(device.to_owned()).or_default();
        if record.info == info {
            return false;
        }
        let model = info.model().cloned().or_else(|| record.kept.model.clone());
        let android = info
            .android()
            .cloned()
            .or_else(|| record.kept.android.clone());
        let kept_changed = record.kept.model != model || record.kept.android != android;
        record.kept.model = model;
        record.kept.android = android;
        record.info = info;
        if kept_changed {
            self.save(&book);
        }
        true
    }

    pub(crate) fn opens_links(&self, device: &str) -> bool {
        !lock(&self.book)
            .records
            .get(device)
            .is_some_and(|record| record.kept.asks_before_links)
    }

    pub(crate) fn set_opens_links(&self, device: &str, on: bool) {
        let mut book = lock(&self.book);
        book.records
            .entry(device.to_owned())
            .or_default()
            .kept
            .asks_before_links = !on;
        self.save(&book);
    }

    pub(crate) fn info(&self, paired: &[String]) -> Vec<DeviceInfoRow> {
        let book = lock(&self.book);
        let mut rows: Vec<DeviceInfoRow> = paired
            .iter()
            .filter_map(|key| {
                let record = book.records.get(key)?;
                let shown = record
                    .info
                    .clone()
                    .with_record(record.kept.last_linked, record.unable());
                Some(DeviceInfoRow::new(key, shown))
            })
            .collect();
        rows.sort_by(|a, b| a.key().cmp(b.key()));
        rows
    }

    pub(crate) fn face_told(&self, device: &str, body: &Value) -> bool {
        let Some(face) = face_of(body) else {
            log::debug!("faces: {device} told a face that doesn't add up");
            return false;
        };
        let mut book = lock(&self.book);
        let record = book.records.entry(device.to_owned()).or_default();
        if record.kept.face == face {
            return false;
        }
        record.kept.face = face;
        self.save(&book);
        true
    }

    pub(crate) fn faces(&self, paired: &[String]) -> Vec<FaceRow> {
        let book = lock(&self.book);
        paired
            .iter()
            .filter_map(|key| {
                let face = &book.records.get(key)?.kept.face;
                (*face != Face::default()).then(|| FaceRow::new(key, face))
            })
            .collect()
    }

    pub(crate) fn display_told(&self, device: &str, body: Value) -> Option<DisplayTold> {
        let screen = match Screen::deserialize(&body) {
            Ok(screen) => screen,
            Err(error) => {
                log::debug!("{device} told a display that doesn't add up: {error}");
                return None;
            }
        };
        let display = screen.display;
        let mut book = lock(&self.book);
        let record = book.records.entry(device.to_owned()).or_default();
        let changed = record.screen.as_ref() != Some(&screen);
        record.screen = Some(screen);
        if record.kept.display.as_ref() != Some(&body) {
            record.kept.display = Some(body);
            self.save(&book);
        }
        Some(DisplayTold { display, changed })
    }

    pub(crate) fn screen(&self, device: &str) -> Option<Screen> {
        lock(&self.book).records.get(device)?.screen.clone()
    }

    pub(crate) fn displays(&self) -> Vec<(String, Display)> {
        lock(&self.book)
            .records
            .iter()
            .filter_map(|(key, record)| Some((key.clone(), record.screen.as_ref()?.display)))
            .collect()
    }

    fn save(&self, book: &Book) {
        let kept: HashMap<&String, &Kept> = book
            .records
            .iter()
            .map(|(key, record)| (key, &record.kept))
            .filter(|(_, kept)| **kept != Kept::default())
            .collect();
        if let Err(error) = write_private_json(&self.file, &kept) {
            log::warn!("devices: {KEPT_FILE} could not be written: {error}");
        }
    }
}

pub(crate) async fn device_name(node: &NodeHandle, peer: PublicKey) -> String {
    node.device(&peer.to_string())
        .await
        .ok()
        .flatten()
        .map_or_else(|| UNKNOWN_DEVICE.to_owned(), |device| device.name)
}

fn linking_turned(book: &mut Book, turned: &[(String, bool)]) -> Vec<String> {
    let now = unix_now();
    for (key, linked) in turned {
        let record = book.records.entry(key.clone()).or_default();
        record.kept.last_linked = Some(now);
        if !linked {
            record.info = Info::kept(record.kept.model.clone(), record.kept.android.clone());
        }
    }
    turned.iter().map(|(key, _)| key.clone()).collect()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests;
