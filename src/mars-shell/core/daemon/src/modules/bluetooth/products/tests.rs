use std::env;
use std::fs;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::advert::Scheme;
use super::catalogue::{Category, OwnPictures};
use super::*;
use crate::modules::bluetooth::view::{self, AddressKind, DEVICE};
use crate::util::objmgr::Objects;

pub(crate) const INDEX: &str = r#"{
  "version": 1,
  "brands": ["Google", "Marshall", "Sony", "Samsung", "Apple"],
  "categories": ["earbuds", "speaker", "headphones", "hovercraft"],
  "extensions": ["sony-headphones"],
  "fields": ["id", "brand", "name", "category", "tier", "extension", "picture"],
  "products": [
    ["google-pixel-buds-pro-2", 0, "Pixel Buds Pro 2", 0, 1, 0, 0],
    ["marshall-emberton-ii", 1, "Emberton II", 1, 1, 0, 1],
    ["marshall-emberton-iii", 1, "Emberton III", 1, 1, 0, 2],
    ["sony-wh-1000xm5", 2, "WH-1000XM5", 2, 1, 1, 0],
    ["sony-wh-1000xm5-anc", 2, "WH-1000XM5 ANC", 3, 0, 0, 0],
    ["samsung-galaxy-buds4-pro", 3, "Galaxy Buds4 Pro", 0, 1, 0, 0],
    ["apple-airpods-pro-1st-gen", 4, "AirPods Pro (1st gen)", 0, 1, 0, 0]
  ],
  "keys": {
    "fastpair": {"DA2DB1": 0, "15AE46": 1, "D446A7": 3},
    "samsung": {"0x0167": 5, "0x0168": 5, "0x011716": 1, "0x02": 1},
    "apple": {"0x200E": 6},
    "name": {"Pixel Buds": [0, 1]}
  },
  "colours": [
    [5, "white", ["samsung:0x0168"]],
    [1, "cream", ["fastpair:15AE46", "samsung:0x0167", "smoke:1"]]
  ]
}"#;

pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-bluetooth-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

pub(crate) fn catalogue() -> Catalogue {
    Catalogue::parse(INDEX.as_bytes()).expect("the test index parses")
}

pub(crate) fn device(address: &str, fields: &Value) -> Map<String, Value> {
    let mut device = json!({
        "Address": address, "Alias": address.replace(':', "-"), "Adapter": "/org/bluez/hci0",
        "Paired": false, "Connected": false, "AddressType": "public",
    });
    if let (Some(device), Some(fields)) = (device.as_object_mut(), fields.as_object()) {
        if let Some(name) = fields.get("Name") {
            device.insert("Alias".into(), name.clone());
        }
        device.extend(fields.clone());
    }
    device.as_object().cloned().unwrap_or_default()
}

pub(crate) fn objects(devices: &[(&str, Map<String, Value>)]) -> Objects {
    let mut objs = Objects::new();
    let adapter = json!({"Powered": true, "PowerState": "on", "Discovering": true});
    objs.entry("/org/bluez/hci0".into()).or_default().insert(
        view::ADAPTER.into(),
        adapter.as_object().cloned().unwrap_or_default(),
    );
    for (path, device) in devices {
        objs.entry(format!("/org/bluez/hci0/{path}"))
            .or_default()
            .insert(DEVICE.into(), device.clone());
    }
    objs
}

pub(crate) fn fast_pair_advert(model: [u8; 3]) -> Value {
    json!({"ServiceData": {"0000fe2c-0000-1000-8000-00805f9b34fb": model}, "AddressType": "random"})
}

pub(crate) fn recognised(objs: &Objects, remembered: &Remembered) -> view::Read {
    let catalogue = catalogue();
    let mut read = view::read(Some(objs));
    Recogniser {
        catalogue: &catalogue,
        remembered,
        names: &mut NameMatches::default(),
        twins: &mut Twins::default(),
    }
    .recognise(&mut read.devices);
    read
}

pub(crate) fn product_of<'r>(
    read: &'r view::Read,
    path: &str,
) -> Option<(&'r view::Dev, &'static str)> {
    let catalogue = Box::leak(Box::new(catalogue()));
    let device = read.devices.iter().find(|d| d.path.ends_with(path))?;
    Some((
        device,
        catalogue.product(device.product?.product).id.as_str(),
    ))
}

#[test]
fn the_index_reads_every_field_and_unknown_categories_are_other() {
    let catalogue = catalogue();
    let sony = catalogue.product(catalogue.by_id("sony-wh-1000xm5").expect("listed"));
    assert_eq!(sony.category, Category::Headphones);
    assert_eq!(sony.extension.as_deref(), Some("sony-headphones"));
    assert_eq!(sony.full_name(), "Sony WH-1000XM5");
    let odd = catalogue.product(catalogue.by_id("sony-wh-1000xm5-anc").expect("listed"));
    assert_eq!(odd.category, Category::Other);
    let pictures_of = |id| {
        catalogue
            .product(catalogue.by_id(id).expect("listed"))
            .own_pictures
    };
    assert_eq!(
        pictures_of("marshall-emberton-iii"),
        OwnPictures::StillAndIntro
    );
    assert_eq!(pictures_of("marshall-emberton-ii"), OwnPictures::Still);
    assert_eq!(pictures_of("google-pixel-buds-pro-2"), OwnPictures::None);
}

#[test]
fn only_the_three_byte_pairing_advert_names_a_model() {
    let decoded = |fields: &Value| {
        adverts_of(&device("6F:00:00:00:00:01", fields), AddressKind::Random)
            .first()
            .copied()
    };
    let pairing = Advert {
        key: Scheme::FastPair.key(0x00da_2db1),
        pairing_mode: true,
        pair: None,
    };
    assert_eq!(
        decoded(&fast_pair_advert([0xda, 0x2d, 0xb1])),
        Some(pairing)
    );
    let account =
        json!({"ServiceData": {"0000fe2c-0000-1000-8000-00805f9b34fb": [0, 1, 2, 3, 4, 5]}});
    assert_eq!(decoded(&account), None);
    assert_eq!(decoded(&json!({})), None);
}

#[test]
fn an_unnamed_advert_is_listed_under_its_product_name() {
    let objs = objects(&[(
        "dev_A",
        device("6F:00:00:00:00:01", &fast_pair_advert([0xda, 0x2d, 0xb1])),
    )]);
    let read = recognised(&objs, &Remembered::default());
    let (advert, id) = product_of(&read, "dev_A").expect("recognised");
    assert_eq!(id, "google-pixel-buds-pro-2");
    assert_eq!(advert.name, "Pixel Buds Pro 2");
    assert!(advert.listed_when_found());
}

#[test]
fn the_classic_twin_takes_the_product_and_the_advert_steps_aside() {
    let objs = objects(&[
        (
            "dev_A",
            device("6F:00:00:00:00:01", &fast_pair_advert([0xda, 0x2d, 0xb1])),
        ),
        (
            "dev_B",
            device(
                "AA:00:00:00:00:02",
                &json!({"Name": "Pixel Buds Pro 2", "RSSI": -50}),
            ),
        ),
        (
            "dev_C",
            device(
                "AA:00:00:00:00:03",
                &json!({"Name": "Pixel Buds Pro 2", "RSSI": -80}),
            ),
        ),
    ]);
    let read = recognised(&objs, &Remembered::default());
    let (advert, _) = product_of(&read, "dev_A").expect("recognised");
    assert!(advert.hidden);
    let (twin, id) = product_of(&read, "dev_B").expect("recognised");
    assert_eq!(id, "google-pixel-buds-pro-2");
    assert_eq!(twin.twin_of.as_deref(), Some("/org/bluez/hci0/dev_A"));
    assert_eq!(twin.product.map(|p| p.source), Some(Source::Twin));
    let (farther, _) = product_of(&read, "dev_C").expect("named");
    assert_eq!(farther.twin_of, None);
}

#[test]
fn names_match_the_longest_product_name_they_hold() {
    let catalogue = catalogue();
    let mut names = NameMatches::default();
    let named = |names: &mut NameMatches, name: &str| {
        names
            .product_named(&catalogue, name)
            .map(|at| catalogue.product(at).id.clone())
    };
    assert_eq!(
        named(&mut names, "EMBERTON II").as_deref(),
        Some("marshall-emberton-ii")
    );
    assert_eq!(
        named(&mut names, "Emberton III").as_deref(),
        Some("marshall-emberton-iii")
    );
    assert_eq!(
        named(&mut names, "LE_WH-1000XM5").as_deref(),
        Some("sony-wh-1000xm5")
    );
    assert_eq!(named(&mut names, "Pixel Buds"), None);
    assert_eq!(named(&mut names, "Alice's phone"), None);
}

#[test]
fn a_users_alias_is_kept_over_the_product_name() {
    let alias = json!({"Alias": "Kitchen", "ServiceData": {"0000fe2c-0000-1000-8000-00805f9b34fb": [0x15, 0xae, 0x46]}});
    let objs = objects(&[("dev_A", device("6F:00:00:00:00:01", &alias))]);
    let read = recognised(&objs, &Remembered::default());
    let (speaker, id) = product_of(&read, "dev_A").expect("recognised");
    assert_eq!(id, "marshall-emberton-ii");
    assert_eq!(speaker.name, "Kitchen");
}

#[test]
fn a_paired_device_keeps_the_product_it_was_paired_as() {
    let mut remembered = Remembered::default();
    assert!(remembered.remember("AA:00:00:00:00:09", "sony-wh-1000xm5"));
    assert!(!remembered.remember("AA:00:00:00:00:09", "sony-wh-1000xm5"));
    let objs = objects(&[(
        "dev_A",
        device(
            "AA:00:00:00:00:09",
            &json!({"Name": "Office", "Paired": true}),
        ),
    )]);
    let read = recognised(&objs, &remembered);
    let (headphones, id) = product_of(&read, "dev_A").expect("remembered");
    assert_eq!(id, "sony-wh-1000xm5");
    assert_eq!(
        headphones.product.map(|p| p.source),
        Some(Source::Remembered)
    );
    assert!(!remembered.forget("AA:00:00:00:00:01"));
    assert!(remembered.forget("AA:00:00:00:00:09"));
    assert_eq!(remembered.art_folder("AA:00:00:00:00:09"), None);
}

#[test]
fn remembered_products_survive_a_restart() {
    let folder = scratch("remembered");
    let file = folder.join("mars/bluetooth-products.json");
    let mut remembered = Remembered::default();
    remembered.remember("AA:00:00:00:00:09", "sony-wh-1000xm5");
    remembered.write(&file).expect("written");
    assert_eq!(Remembered::read(&file), remembered);
    assert_eq!(
        Remembered::read(&folder.join("none.json")),
        Remembered::default()
    );
}

#[test]
fn a_twin_keeps_its_product_once_paired_and_its_advert_stays_hidden() {
    let catalogue = catalogue();
    let mut names = NameMatches::default();
    let mut twins = Twins::default();
    let remembered = Remembered::default();
    let mut recognise = |objs: &Objects| {
        let mut read = view::read(Some(objs));
        Recogniser {
            catalogue: &catalogue,
            remembered: &remembered,
            names: &mut names,
            twins: &mut twins,
        }
        .recognise(&mut read.devices);
        read
    };
    let unpaired = json!({"Name": "Speaker 42", "Alias": "Speaker 42"});
    let paired = json!({"Name": "Speaker 42", "Alias": "Speaker 42", "Paired": true});
    let named_advert = (
        "dev_A",
        device(
            "6F:00:00:00:00:01",
            &json!({"Name": "Speaker 42", "ServiceData": {"0000fe2c-0000-1000-8000-00805f9b34fb": [0x15, 0xae, 0x46]}, "AddressType": "random"}),
        ),
    );
    recognise(&objects(&[
        named_advert.clone(),
        ("dev_B", device("AA:00:00:00:00:02", &unpaired)),
    ]));
    let read = recognise(&objects(&[
        named_advert,
        ("dev_B", device("AA:00:00:00:00:02", &paired)),
    ]));
    let twin = read
        .devices
        .iter()
        .find(|d| d.path.ends_with("dev_B"))
        .expect("listed");
    assert_eq!(twin.product.map(|p| p.source), Some(Source::Twin));
    assert!(twin.product.is_some_and(|p| p.source.worth_remembering()));
    let advert_now = read
        .devices
        .iter()
        .find(|d| d.path.ends_with("dev_A"))
        .expect("listed");
    assert!(advert_now.hidden);
}

#[test]
fn a_keyboard_is_never_the_twin_of_earbuds() {
    let objs = objects(&[
        (
            "dev_A",
            device("6F:00:00:00:00:01", &fast_pair_advert([0xda, 0x2d, 0xb1])),
        ),
        (
            "dev_B",
            device(
                "AA:00:00:00:00:02",
                &json!({"Name": "Pixel Buds Pro 2", "Icon": "input-keyboard", "RSSI": -30}),
            ),
        ),
    ]);
    let read = recognised(&objs, &Remembered::default());
    let keyboard = read
        .devices
        .iter()
        .find(|d| d.path.ends_with("dev_B"))
        .expect("listed");
    assert_eq!(keyboard.product, None);
    assert_eq!(keyboard.twin_of, None);
}

#[test]
fn the_strongest_advert_takes_the_twin_and_every_advert_of_it_steps_aside() {
    let advert_at = |rssi: i64| {
        let mut advert = fast_pair_advert([0xda, 0x2d, 0xb1]);
        advert["RSSI"] = json!(rssi);
        advert
    };
    let objs = objects(&[
        ("dev_A", device("6F:00:00:00:00:01", &advert_at(-80))),
        ("dev_B", device("6F:00:00:00:00:02", &advert_at(-40))),
        (
            "dev_C",
            device("AA:00:00:00:00:03", &json!({"Name": "Pixel Buds Pro 2"})),
        ),
    ]);
    let read = recognised(&objs, &Remembered::default());
    let (weaker, _) = product_of(&read, "dev_A").expect("recognised");
    let (stronger, _) = product_of(&read, "dev_B").expect("recognised");
    assert!(weaker.hidden && stronger.hidden);
    let (twin, _) = product_of(&read, "dev_C").expect("recognised");
    assert_eq!(twin.twin_of.as_deref(), Some(stronger.path.as_str()));
}
