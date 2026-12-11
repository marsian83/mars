use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mars_link_core::LinkKind;
use serde_json::json;

use super::*;
use crate::faces::JPEG_START;
use crate::hash::hash_of;

const KEY: &str = "devicekey";

fn jpeg(fill: u8) -> Vec<u8> {
    let mut bytes = JPEG_START.to_vec();
    bytes.extend([fill; 64]);
    bytes
}

fn view(key: &str, linked: bool) -> DeviceView {
    DeviceView {
        key: key.to_owned(),
        name: key.to_owned(),
        link: linked.then_some(LinkKind::Wifi),
        address: String::new(),
        presence: String::new(),
        direct_group: None,
    }
}

fn paired() -> Vec<String> {
    vec![KEY.to_owned()]
}

fn shown_info(devices: &Devices) -> Value {
    let Some(row) = devices.info(&paired()).into_iter().next() else {
        return Value::Null;
    };
    let fields = serde_json::to_value(row).expect("a row as json")["info"].clone();
    let unwrapped: serde_json::Map<String, Value> = fields
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, variant)| (key.clone(), variant["value"].clone()))
        .collect();
    Value::Object(unwrapped)
}

fn last_linked(devices: &Devices) -> Option<u64> {
    shown_info(devices)["lastLinked"].as_u64()
}

fn unable(devices: &Devices) -> Value {
    shown_info(devices)["unable"].clone()
}

fn kept_row(model: &str) -> DeviceInfoRow {
    DeviceInfoRow::new(
        KEY,
        Info::kept(Some(model.into()), None).with_record(None, Vec::new()),
    )
}

fn screen_body() -> Value {
    json!({"width":1080,"height":2400,"rotation":0,"density":420,"xdpi":400.0,"ydpi":400.0,
           "corners":[0,0,0,0],"cutouts":[],"folds":[]})
}

fn devices() -> (tempdir::Dir, Devices) {
    let dir = tempdir::Dir::new();
    let devices = Devices::load(dir.path());
    (dir, devices)
}

mod tempdir {
    use std::path::Path;
    use std::path::PathBuf;

    pub(super) struct Dir(PathBuf);

    impl Dir {
        pub(super) fn new() -> Self {
            let mut name = [0u8; 8];
            getrandom::fill(&mut name).expect("randomness");
            let name = u64::from_ne_bytes(name);
            let path = std::env::temp_dir().join(format!("mars-link-devices-{name:016x}"));
            std::fs::create_dir_all(&path).expect("a temp folder");
            Self(path)
        }

        pub(super) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }
}

#[test]
fn colours_alone_need_no_picture() {
    let (_dir, devices) = devices();
    let told = devices.face_told(KEY, &json!({"colours": ["#112233", "#AABBCC"]}));
    assert_eq!(
        told,
        Told {
            changed: true,
            ask: None
        }
    );
    let rows = devices.faces(&paired());
    assert_eq!(rows[0], FaceRow::new(KEY, &["#112233", "#aabbcc"], ""));
}

#[test]
fn a_new_picture_is_asked_for_once_and_kept() {
    let (_dir, devices) = devices();
    let bytes = jpeg(1);
    let hash = hash_of(&bytes);
    let body = json!({"colours": ["#112233"], "picture": hash});
    assert_eq!(
        devices.face_told(KEY, &body).ask.as_deref(),
        Some(hash.as_str())
    );
    assert!(devices.picture_sent(
        KEY,
        &json!({"picture": hash, "jpeg": STANDARD.encode(&bytes)})
    ));
    assert_eq!(devices.face_told(KEY, &body), Told::default());
    let picture = devices.faces(&paired())[0].picture().to_owned();
    assert_eq!(fs::read(picture).expect("the saved picture"), bytes);
}

#[test]
fn a_picture_that_does_not_match_its_hash_is_refused() {
    let (_dir, devices) = devices();
    let hash = hash_of(&jpeg(1));
    devices.face_told(KEY, &json!({"colours": [], "picture": hash}));
    let other = STANDARD.encode(jpeg(2));
    assert!(!devices.picture_sent(KEY, &json!({"picture": hash, "jpeg": other})));
    assert_eq!(devices.faces(&paired())[0].picture(), "");
}

#[test]
fn a_new_wallpaper_drops_the_old_picture() {
    let (_dir, devices) = devices();
    let first = jpeg(1);
    let first_hash = hash_of(&first);
    devices.face_told(KEY, &json!({"colours": [], "picture": first_hash}));
    devices.picture_sent(
        KEY,
        &json!({"picture": first_hash, "jpeg": STANDARD.encode(&first)}),
    );
    let old = devices.faces(&paired())[0].picture().to_owned();
    devices.face_told(KEY, &json!({"colours": ["#000000"]}));
    assert!(!Path::new(&old).exists());
}

#[test]
fn nonsense_faces_are_ignored() {
    let (_dir, devices) = devices();
    for body in [
        json!({}),
        json!({"colours": ["red"]}),
        json!({"colours": ["#000000", "#000000", "#000000", "#000000"]}),
        json!({"colours": [], "picture": "../../etc"}),
    ] {
        assert_eq!(devices.face_told(KEY, &body), Told::default());
    }
    assert!(devices.faces(&paired()).is_empty());
}

#[test]
fn face_screen_and_model_outlive_the_daemon() {
    let (dir, devices) = devices();
    devices.face_told(KEY, &json!({"colours": ["#123456"]}));
    devices.info_told(KEY, &json!({"battery": 50, "model": "Pixel"}));
    let told = devices
        .display_told(KEY, screen_body())
        .expect("a valid display");
    assert!(told.changed);
    assert!(
        !devices
            .display_told(KEY, screen_body())
            .expect("valid")
            .changed
    );
    let again = Devices::load(dir.path());
    assert_eq!(again.faces(&paired()).len(), 1);
    assert!(again.screen(KEY).is_some());
    assert_eq!(again.info(&paired()), vec![kept_row("Pixel")]);
}

#[test]
fn unlinking_keeps_only_the_kept_facts() {
    let (_dir, devices) = devices();
    devices.sync(&[view(KEY, true)]);
    devices.info_told(KEY, &json!({"battery": 50, "model": "Pixel"}));
    let synced = devices.sync(&[view(KEY, false)]);
    assert_eq!(synced.info_changed, vec![KEY.to_owned()]);
    let shown = shown_info(&devices);
    assert_eq!(shown["model"], "Pixel");
    assert_eq!(shown["battery"], Value::Null);
    assert_eq!(devices.sync(&[view(KEY, false)]), Synced::default());
}

#[test]
fn forgetting_drops_everything_and_tells_every_hook() {
    let (dir, devices) = devices();
    let told = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&told);
    devices.on_forget(move |device| {
        assert_eq!(device, KEY);
        counted.fetch_add(1, Ordering::SeqCst);
    });
    devices.face_told(KEY, &json!({"colours": ["#123456"]}));
    devices.display_told(KEY, screen_body());
    let synced = devices.sync(&[]);
    assert_eq!(synced.forgotten, vec![KEY.to_owned()]);
    assert_eq!(told.load(Ordering::SeqCst), 1);
    let again = Devices::load(dir.path());
    assert!(again.faces(&paired()).is_empty());
    assert!(again.screen(KEY).is_none());
}

#[test]
fn the_pairing_description_is_kept_once_paired() {
    let (_dir, devices) = devices();
    let description = json!({"model": "Pixel", "screen": screen_body()}).to_string();
    devices.described(KEY, &Asker::described(description.as_bytes()));
    devices.sync(&[]);
    assert!(devices.screen(KEY).is_none());
    devices.sync(&[view(KEY, true)]);
    assert!(devices.screen(KEY).is_some());
}

#[test]
fn old_faces_move_into_the_one_file() {
    let dir = tempdir::Dir::new();
    let faces = dir.path().join("faces");
    fs::create_dir_all(&faces).expect("a faces folder");
    fs::write(
        faces.join("faces.json"),
        json!({KEY: {"colours": ["#123456"], "picture": ""}}).to_string(),
    )
    .expect("the old file");
    assert_eq!(Devices::load(dir.path()).faces(&paired()).len(), 1);
    assert!(!faces.join("faces.json").exists());
    assert_eq!(Devices::load(dir.path()).faces(&paired()).len(), 1);
}

#[test]
fn capabilities_are_replaced_on_every_link_and_go_with_the_device() {
    let (_dir, devices) = devices();
    devices.capabilities_told(KEY, &json!({"incomingCapabilities": ["mars.url.open", 7]}));
    assert!(devices.supports(KEY, "mars.url.open"));
    devices.capabilities_told(
        KEY,
        &json!({"incomingCapabilities": ["mars.display.start"]}),
    );
    assert!(!devices.supports(KEY, "mars.url.open"));
    assert!(devices.supports(KEY, "mars.display.start"));
    devices.capabilities_told(KEY, &json!({}));
    assert!(!devices.supports(KEY, "mars.display.start"));
    devices.capabilities_told(KEY, &json!({"incomingCapabilities": ["mars.url.open"]}));
    devices.sync(&[view(KEY, false)]);
    assert!(devices.supports(KEY, "mars.url.open"));
    devices.forget(KEY);
    assert!(!devices.supports(KEY, "mars.url.open"));
}

#[test]
fn the_last_link_is_stamped_on_linking_and_unlinking_and_outlives_the_daemon() {
    let (dir, devices) = devices();
    let before = unix_now();
    assert_eq!(devices.sync(&[view(KEY, true)]).info_changed, paired());
    let linked = last_linked(&devices).expect("a stamp once linked");
    assert!(linked >= before);
    assert_eq!(devices.sync(&[view(KEY, false)]).info_changed, paired());
    let unlinked = last_linked(&devices).expect("a stamp once unlinked");
    assert!(unlinked >= linked);
    assert_eq!(last_linked(&Devices::load(dir.path())), Some(unlinked));
    devices.forget(KEY);
    assert_eq!(last_linked(&Devices::load(dir.path())), None);
}

#[test]
fn a_device_that_has_not_told_its_capabilities_blocks_nothing() {
    let (_dir, devices) = devices();
    devices.sync(&[view(KEY, true)]);
    assert_eq!(unable(&devices), json!([]));
    assert!(!devices.supports(KEY, "mars.display.start"));
}

#[test]
fn the_controls_an_app_cannot_do_follow_its_capabilities() {
    let (_dir, devices) = devices();
    let changed = devices.capabilities_told(
        KEY,
        &json!({"incomingCapabilities": ["mars.audio.speaker", "mars.display.start"]}),
    );
    assert!(changed);
    assert_eq!(unable(&devices), json!(["microphone", "webcam"]));
    let again = devices.capabilities_told(
        KEY,
        &json!({"incomingCapabilities": ["mars.display.start", "mars.audio.speaker", "mars.ping"]}),
    );
    assert!(!again);
}

#[test]
fn links_open_until_turned_off_and_the_choice_outlives_the_daemon_but_not_a_forget() {
    let (dir, devices) = devices();
    assert!(devices.opens_links(KEY));
    devices.set_opens_links(KEY, false);
    assert!(!Devices::load(dir.path()).opens_links(KEY));
    devices.sync(&[]);
    assert!(Devices::load(dir.path()).opens_links(KEY));
}
