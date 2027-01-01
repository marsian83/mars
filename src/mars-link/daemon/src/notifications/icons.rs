use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mars_link_core::write_private_atomic;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use super::note::is_package;
use crate::hash::hash_of;
use crate::hash::is_hash;
use crate::state_files::read_json;
use crate::state_files::write_private_json;

const DIR: &str = "notification-icons";
const USES_FILE: &str = "uses.json";
const EXTENSION: &str = "png";
const MOST_ICON_BYTES: usize = 128 * 1024;
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";
const PRIVATE_DIR: u32 = 0o700;
const MOST_PER_APP: usize = 3;
const MOST_ICONS: usize = 200;
const USE_STAMP_STEP: u64 = 60 * 60;

#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub(crate) struct IconName {
    pub(crate) app: String,
    pub(crate) hash: String,
}

impl IconName {
    pub(crate) fn read(body: &Value) -> Option<Self> {
        let text = |field: &str| body.get(field).and_then(Value::as_str);
        Some(Self {
            app: text("app").filter(|app| is_package(app))?.to_owned(),
            hash: text("icon").filter(|hash| is_hash(hash))?.to_owned(),
        })
    }

    fn file_name(&self) -> String {
        format!("{}-{}.{EXTENSION}", self.app, self.hash)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Use {
    devices: BTreeSet<String>,
    used: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Uses {
    icons: HashMap<String, Use>,
}

impl Uses {
    fn touch(&mut self, file: &str, device: &str, now: u64) -> bool {
        let entry = self.icons.entry(file.to_owned()).or_default();
        let new_device = entry.devices.insert(device.to_owned());
        let stale = now.saturating_sub(entry.used) >= USE_STAMP_STEP;
        if stale {
            entry.used = now;
        }
        new_device || stale
    }

    fn swept(&mut self) -> Vec<String> {
        let mut newest_first: Vec<(String, u64)> = self
            .icons
            .iter()
            .map(|(file, entry)| (file.clone(), entry.used))
            .collect();
        newest_first.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut per_app: HashMap<String, usize> = HashMap::new();
        let mut kept = 0;
        let mut dropped = Vec::new();
        for (file, _) in newest_first {
            let count = per_app.entry(app_of(&file).to_owned()).or_default();
            *count += 1;
            if *count > MOST_PER_APP || kept == MOST_ICONS {
                self.icons.remove(&file);
                dropped.push(file);
            } else {
                kept += 1;
            }
        }
        dropped
    }

    fn forget(&mut self, device: &str) -> Vec<String> {
        let mut dropped = Vec::new();
        self.icons.retain(|file, entry| {
            entry.devices.remove(device);
            let still_used = !entry.devices.is_empty();
            if !still_used {
                dropped.push(file.clone());
            }
            still_used
        });
        dropped
    }
}

fn app_of(file: &str) -> &str {
    file.rsplit_once('-').map_or(file, |(app, _)| app)
}

pub(crate) struct Icons {
    dir: PathBuf,
    uses: Uses,
}

impl Icons {
    pub(crate) fn new(state_dir: &Path) -> Self {
        let dir = state_dir.join(DIR);
        let uses = read_json(&dir.join(USES_FILE))
            .inspect_err(|error| log::warn!("{USES_FILE} could not be read: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let icons = Self { dir, uses };
        icons.drop_unlisted();
        icons
    }

    pub(crate) fn saved(&mut self, name: &IconName, device: &str) -> Option<String> {
        let file = name.file_name();
        let path = self.dir.join(&file);
        if !path.is_file() {
            if self.uses.icons.remove(&file).is_some() {
                self.save_uses();
            }
            return None;
        }
        if self.uses.touch(&file, device, now()) {
            self.save_uses();
        }
        Some(path.to_string_lossy().into_owned())
    }

    pub(crate) fn save(&mut self, name: &IconName, body: &Value, device: &str) -> bool {
        let Some(bytes) = body
            .get("png")
            .and_then(Value::as_str)
            .and_then(|png| STANDARD.decode(png).ok())
        else {
            return false;
        };
        if bytes.len() > MOST_ICON_BYTES
            || !bytes.starts_with(PNG_START)
            || hash_of(&bytes) != name.hash
        {
            log::debug!("an icon for {} doesn't match what was told", name.app);
            return false;
        }
        let file = name.file_name();
        if let Err(error) = self.write(&file, &bytes) {
            log::warn!("the icon for {} could not be saved: {error}", name.app);
            return false;
        }
        self.uses.touch(&file, device, now());
        let dropped = self.uses.swept();
        self.remove(&dropped);
        self.save_uses();
        true
    }

    pub(crate) fn devices(&self) -> BTreeSet<String> {
        let used_by = self.uses.icons.values().map(|entry| &entry.devices);
        used_by.flatten().cloned().collect()
    }

    pub(crate) fn forget(&mut self, device: &str) {
        let mut uses = self.uses.icons.values();
        if !uses.any(|entry| entry.devices.contains(device)) {
            return;
        }
        let dropped = self.uses.forget(device);
        self.remove(&dropped);
        self.save_uses();
    }

    fn write(&self, file: &str, bytes: &[u8]) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(PRIVATE_DIR)
            .create(&self.dir)?;
        write_private_atomic(&self.dir.join(file), bytes)
    }

    fn remove(&self, files: &[String]) {
        for file in files {
            fs::remove_file(self.dir.join(file)).ok();
        }
    }

    fn drop_unlisted(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let is_icon = Path::new(name)
                .extension()
                .is_some_and(|extension| extension == EXTENSION);
            if is_icon && !self.uses.icons.contains_key(name) {
                fs::remove_file(entry.path()).ok();
            }
        }
    }

    fn save_uses(&self) {
        if let Err(error) = write_private_json(&self.dir.join(USES_FILE), &self.uses) {
            log::warn!("{USES_FILE} could not be saved: {error}");
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TABLET: &str = "tablet";
    const PHONE: &str = "phone";
    const CHAT: &str = "org.example.chat";

    fn png(variant: u8) -> Vec<u8> {
        let mut bytes = PNG_START.to_vec();
        bytes.extend_from_slice(b"rest of a picture");
        bytes.push(variant);
        bytes
    }

    fn sent(app: &str, bytes: &[u8]) -> Value {
        json!({"app": app, "icon": hash_of(bytes), "png": STANDARD.encode(bytes)})
    }

    fn scratch(name: &str) -> PathBuf {
        let process = std::process::id();
        let dir = std::env::temp_dir().join(format!("mars-link-icons-{name}-{process}"));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    fn saved_from(icons: &mut Icons, app: &str, bytes: &[u8], device: &str) -> IconName {
        let body = sent(app, bytes);
        let name = IconName::read(&body).unwrap();
        assert!(icons.save(&name, &body, device));
        name
    }

    fn chat_file(variant: u64) -> String {
        IconName {
            app: CHAT.to_owned(),
            hash: format!("{variant:016x}"),
        }
        .file_name()
    }

    #[test]
    fn two_devices_keep_their_own_icon_of_one_app() {
        let dir = scratch("two");
        let mut icons = Icons::new(&dir);
        let tablet = saved_from(&mut icons, CHAT, &png(1), TABLET);
        let phone = saved_from(&mut icons, CHAT, &png(2), PHONE);
        assert!(icons.saved(&tablet, TABLET).is_some());
        assert!(icons.saved(&phone, PHONE).is_some());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_app_keeps_only_its_newest_few_icons() {
        let mut uses = Uses::default();
        let newest = u64::try_from(MOST_PER_APP).unwrap();
        for variant in 0..=newest {
            uses.touch(&chat_file(variant), TABLET, 10_000 + variant);
        }
        assert_eq!(uses.swept(), [chat_file(0)]);
        assert_eq!(uses.icons.len(), MOST_PER_APP);
    }

    #[test]
    fn the_cache_has_a_total_cap() {
        let mut uses = Uses::default();
        for index in 0..=MOST_ICONS {
            let file = IconName {
                app: format!("org.example.app{index}"),
                hash: "0123456789abcdef".to_owned(),
            }
            .file_name();
            uses.touch(&file, TABLET, 10_000 + u64::try_from(index).unwrap());
        }
        assert_eq!(
            uses.swept(),
            [format!("org.example.app0-0123456789abcdef.{EXTENSION}")]
        );
    }

    #[test]
    fn forgetting_a_device_drops_only_the_icons_no_one_else_uses() {
        let dir = scratch("forget");
        let mut icons = Icons::new(&dir);
        let shared = saved_from(&mut icons, CHAT, &png(1), TABLET);
        icons.saved(&shared, PHONE);
        let own = saved_from(&mut icons, "org.example.mail", &png(2), TABLET);
        icons.forget(TABLET);
        assert!(icons.saved(&shared, PHONE).is_some());
        assert!(icons.saved(&own, TABLET).is_none());
        assert!(Icons::new(&dir).saved(&shared, PHONE).is_some());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_forgotten_device_leaves_the_saved_uses_of_an_icon_it_shared() {
        let dir = scratch("forget-shared");
        let mut icons = Icons::new(&dir);
        let shared = saved_from(&mut icons, CHAT, &png(1), TABLET);
        icons.saved(&shared, PHONE);
        icons.forget(TABLET);
        let again = Icons::new(&dir);
        assert_eq!(again.devices(), BTreeSet::from([PHONE.to_owned()]));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_wrong_icon_or_an_answer_without_a_picture_is_refused() {
        let dir = scratch("refused");
        let mut icons = Icons::new(&dir);
        let mut lying = sent(CHAT, &png(1));
        lying["icon"] = json!("0000000000000000");
        let name = IconName::read(&lying).unwrap();
        assert!(!icons.save(&name, &lying, TABLET));
        let gif = sent(CHAT, b"GIF89a");
        assert!(!icons.save(&IconName::read(&gif).unwrap(), &gif, TABLET));
        let none = json!({"app": CHAT, "icon": "0123456789abcdef"});
        assert!(!icons.save(&IconName::read(&none).unwrap(), &none, TABLET));
        assert!(IconName::read(&sent("../escape", &png(1))).is_none());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_file_the_uses_dont_list_is_swept_on_start() {
        let dir = scratch("unlisted");
        let stray = dir.join(DIR).join(chat_file(1));
        fs::create_dir_all(stray.parent().unwrap()).unwrap();
        fs::write(&stray, png(1)).unwrap();
        Icons::new(&dir);
        assert!(!stray.exists());
        fs::remove_dir_all(dir).ok();
    }
}
