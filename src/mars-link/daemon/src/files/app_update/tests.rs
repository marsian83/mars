use mars_link_files::Failure;
use mars_link_files::Refusal;

use super::*;

const SHA: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn key(byte: u8) -> PublicKey {
    PublicKey::from_bytes([byte; 32])
}

#[test]
fn the_version_file_reads_back() {
    let text = format!(
        "versionCode=466448\nversionName=0.1.0\nsha256={}\n",
        SHA.to_uppercase()
    );
    assert_eq!(
        AppBuild::parse(&text),
        Some(AppBuild {
            version_code: 466_448,
            version_name: "0.1.0".to_owned(),
            sha256: SHA.to_owned(),
        })
    );
    assert_eq!(AppBuild::parse("versionCode=5\nversionName=0.1.0\n"), None);
    assert_eq!(
        AppBuild::parse(&format!("versionCode=x\nsha256={SHA}")),
        None
    );
    assert_eq!(
        AppBuild::parse(&format!("versionCode=0\nsha256={SHA}")),
        None
    );
    assert_eq!(AppBuild::parse("versionCode=5\nsha256=abc"), None);
}

#[test]
fn only_an_older_app_that_tells_its_version_gets_one_offer_per_version() {
    let mut ledger = Ledger::default();
    let phone = key(1);
    assert!(!ledger.claim(phone, None, 10));
    assert!(!ledger.claim(phone, Some(10), 10));
    assert!(!ledger.claim(phone, Some(11), 10));
    assert!(ledger.claim(phone, Some(9), 10));
    ledger.running.insert(TransferId(1), phone);
    assert!(!ledger.claim(phone, Some(9), 10));
    assert_eq!(
        ledger.ended(TransferId(1), Outcome::Done),
        UpdateEnded::Over
    );
    assert!(!ledger.claim(phone, Some(9), 10));
    assert!(ledger.claim(phone, Some(9), 11));
    assert!(ledger.claim(key(2), Some(9), 11));
}

#[test]
fn a_failed_update_is_offered_again_and_a_refused_one_is_not() {
    let mut ledger = Ledger::default();
    let phone = key(1);
    assert!(ledger.claim(phone, Some(1), 2));
    ledger.running.insert(TransferId(1), phone);
    let retry = Retry {
        peer: phone,
        on_device: 1,
    };
    assert_eq!(
        ledger.ended(TransferId(1), Outcome::Failed(Failure::LinkLost)),
        UpdateEnded::Retry(retry)
    );
    assert!(ledger.claim(phone, Some(1), 2));
    ledger.running.insert(TransferId(2), phone);
    assert_eq!(
        ledger.ended(TransferId(2), Outcome::Refused(Refusal::Declined)),
        UpdateEnded::Over
    );
    assert!(!ledger.claim(phone, Some(1), 2));
    assert_eq!(
        ledger.ended(TransferId(3), Outcome::Done),
        UpdateEnded::NotAnUpdate
    );
}

#[test]
fn a_failed_update_is_retried_a_few_times_only() {
    let mut ledger = Ledger::default();
    let phone = key(1);
    for transfer in 1..=RETRIES + 1 {
        assert!(ledger.claim(phone, Some(1), 2));
        ledger
            .running
            .insert(TransferId(u64::from(transfer)), phone);
        let ended = ledger.ended(
            TransferId(u64::from(transfer)),
            Outcome::Failed(Failure::NoAnswer),
        );
        assert_eq!(matches!(ended, UpdateEnded::Retry(_)), transfer <= RETRIES);
    }
}

#[test]
fn a_check_offers_the_same_version_again_but_not_twice_at_once() {
    let mut ledger = Ledger::default();
    let phone = key(1);
    assert!(ledger.claim(phone, Some(1), 2));
    ledger.running.insert(TransferId(1), phone);
    assert_eq!(
        ledger.ended(TransferId(1), Outcome::Refused(Refusal::Declined)),
        UpdateEnded::Over
    );
    ledger.forget(phone);
    assert!(ledger.claim(phone, Some(1), 2));
    ledger.running.insert(TransferId(2), phone);
    ledger.forget(phone);
    assert!(!ledger.claim(phone, Some(1), 2));
}

#[test]
fn the_app_is_sent_only_when_it_matches_its_version_file() {
    let folder = std::env::temp_dir().join(format!("mars-link-app-update-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let app = folder.join("mars-link.apk");
    fs::write(&app, b"test").unwrap();
    assert!(read_build(&app).is_none());
    fs::write(
        version_path(&app),
        format!("versionCode=3\nversionName=0.1.0\nsha256={SHA}\n"),
    )
    .unwrap();
    assert_eq!(read_build(&app).map(|build| build.version_code), Some(3));
    assert_eq!(open_checked(&app, SHA).map(|(_, size)| size), Some(4));
    fs::write(&app, b"tset").unwrap();
    assert!(open_checked(&app, SHA).is_none());
    fs::remove_dir_all(&folder).ok();
}
