use std::path::Path;

use serde_json::{Value, json};

use super::announced::{announced, by_appearance, by_class};
use super::catalogue::{Catalogue, Category};
use super::likely::likely;
use super::worded::worded;

const LISTED_NAMES_RIGHT_PERCENT: usize = 95;
const LISTED_NAMES_WORDED_PERCENT: usize = 33;

fn sent(fields: &Value) -> Option<Category> {
    announced(fields.as_object().expect("an object"), &[])
}

#[test]
fn a_low_energy_type_code_names_what_the_classic_one_cannot() {
    for (code, category) in [
        (0x0941, Category::Earbuds),
        (0x0943, Category::Headphones),
        (0x0944, Category::Neckband),
        (0x0842, Category::Soundbar),
        (0x0a42, Category::HearingAids),
        (0x03c2, Category::Mouse),
        (0x03c9, Category::Trackpad),
        (0x03c7, Category::Stylus),
        (0x00c2, Category::Watch),
        (0x08c1, Category::Car),
        (0x0087, Category::Tablet),
    ] {
        assert_eq!(by_appearance(code), Some(category), "{code:#06x}");
    }
    assert_eq!(by_appearance(0), None);
    assert_eq!(by_appearance(0x03c0), None);
}

#[test]
fn a_classic_type_code_gives_the_kind_whatever_services_it_carries() {
    for (code, category) in [
        (0x0024_0404, Category::Audio),
        (0x0024_0408, Category::Audio),
        (0x0024_0414, Category::Speaker),
        (0x0024_0418, Category::Headphones),
        (0x0024_0420, Category::Car),
        (0x0024_044c, Category::HearingAids),
        (0x005a_020c, Category::Phone),
        (0x0000_0704, Category::Watch),
        (0x0000_2508, Category::Controller),
        (0x0000_2540, Category::Keyboard),
        (0x0000_2580, Category::Mouse),
        (0x0000_25c0, Category::Keyboard),
        (0x0004_0680, Category::Printer),
    ] {
        assert_eq!(by_class(code), Some(category), "{code:#010x}");
    }
    assert_eq!(by_class(0x0000_1f00), None);
}

#[test]
fn the_low_energy_code_wins_over_the_classic_one() {
    let both = json!({"Class": 0x24_0404, "Appearance": 0x0941});
    assert_eq!(sent(&both), Some(Category::Earbuds));
    let unknown_appearance = json!({"Class": 0x24_0414, "Appearance": 0});
    assert_eq!(sent(&unknown_appearance), Some(Category::Speaker));
}

#[test]
fn a_hearing_service_makes_a_hearing_aid_of_any_device() {
    let service = "00001854-0000-1000-8000-00805f9b34fb".to_string();
    let headset = json!({"Class": 0x24_0404});
    let fields = headset.as_object().expect("an object");
    assert_eq!(announced(fields, &[service]), Some(Category::HearingAids));
}

#[test]
fn a_longer_phrase_wins_over_a_word_in_it() {
    assert_eq!(worded("Acme Buds Wireless 3"), Some(Category::Neckband));
    assert_eq!(worded("Acme Buds 3"), Some(Category::Earbuds));
    assert_eq!(worded("Acme Buds Max"), Some(Category::Headphones));
    assert_eq!(worded("Acme Open Earbuds"), Some(Category::OpenEar));
    assert_eq!(worded("FreeBuds"), Some(Category::Earbuds));
    assert_eq!(worded("AcmeWatch2"), Some(Category::Watch));
    assert_eq!(worded("Acme Pro Wireless"), None);
    assert_eq!(worded("Stage Monitor"), None);
}

#[test]
fn a_capital_inside_a_word_splits_it_only_where_that_says_more() {
    for (name, category) in [
        ("Alice's iPhone", Category::Phone),
        ("iPad", Category::Tablet),
        ("MacBook Pro", Category::Computer),
        ("HP LaserJet 400", Category::Printer),
        ("DeskJet 2700", Category::Printer),
        ("OfficeJet Pro", Category::Printer),
        ("GoPro 1234", Category::Camera),
        ("CarPlay 12", Category::Car),
        ("PartyBox 110", Category::Speaker),
        ("AirPods Max", Category::Headphones),
    ] {
        assert_eq!(worded(name), Some(category), "{name}");
    }
    assert_eq!(worded("Acme Go Pro"), None);
}

#[test]
fn a_name_only_refines_a_type_code_of_its_own_family() {
    let headset = Some(Category::Audio);
    assert_eq!(likely(Some("Acme Buds"), headset), Some(Category::Earbuds));
    assert_eq!(likely(Some("Acme 700"), headset), headset);
    assert_eq!(likely(None, headset), headset);
    let phone = Some(Category::Phone);
    assert_eq!(likely(Some("Bob's Tag"), phone), phone);
    assert_eq!(likely(Some("Acme Watch"), phone), Some(Category::Watch));
    assert_eq!(likely(Some("Acme Watch"), None), Some(Category::Watch));
    assert_eq!(likely(Some("Acme"), None), None);
}

#[test]
fn the_words_are_right_about_the_listed_products() {
    let index = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../mars/.local/share/mars/data/devices/index.json");
    let catalogue = Catalogue::read(&index).expect("the shipped list");
    let known: Vec<_> = catalogue
        .products()
        .iter()
        .filter(|product| product.category != Category::Other)
        .collect();
    let guessed: Vec<_> = known
        .iter()
        .filter_map(|product| worded(&product.name).map(|guess| (product, guess)))
        .collect();
    let wrong: Vec<String> = guessed
        .iter()
        .filter(|(product, guess)| product.category != *guess)
        .map(|(product, guess)| format!("{}: {:?}, not {guess:?}", product.name, product.category))
        .collect();
    let right = guessed.len() - wrong.len();
    assert!(
        right * 100 >= guessed.len() * LISTED_NAMES_RIGHT_PERCENT
            && guessed.len() * 100 >= known.len() * LISTED_NAMES_WORDED_PERCENT,
        "{right} right of {} worded, of {} listed:\n{}",
        guessed.len(),
        known.len(),
        wrong.join("\n")
    );
}
