#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::net::SocketAddr;

use mars_link_proto::DirectGroup;
use mars_link_proto::Identity;
use mars_link_proto::JoinRequest;
use mars_link_proto::Joining;
use mars_link_proto::OneTimeSecret;
use mars_link_proto::PairingCode;
use mars_link_proto::PairingError;

fn code(laptop: &Identity, secret: &OneTimeSecret) -> PairingCode {
    PairingCode {
        laptop: laptop.public(),
        secret: secret.clone(),
        addresses: vec![
            "10.42.0.1:51234".parse().unwrap(),
            "[fd00::1]:51234".parse().unwrap(),
        ],
        group: Some(DirectGroup {
            name: "DIRECT-ml-laptop".to_owned(),
            passphrase: "a passphrase".to_owned(),
        }),
    }
}

#[test]
fn both_sides_end_with_each_others_key_and_name_and_one_secret() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();

    let (joining, hello) = Joining::start(&device, &code(&laptop, &secret), "Galaxy Tab");
    let request = JoinRequest::read(&laptop, &secret, &hello).unwrap();
    assert_eq!(request.device(), device.public());
    assert_eq!(request.device_name(), "Galaxy Tab");

    let (reply, on_laptop) = request.accept("laptop");
    let on_device = joining.finish(&reply).unwrap();

    assert_eq!(on_device.peer, laptop.public());
    assert_eq!(on_device.peer_name, "laptop");
    assert_eq!(on_laptop.peer, device.public());
    assert!(on_device.secret == on_laptop.secret);
}

#[test]
fn a_different_one_time_secret_is_rejected_on_the_first_message() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let shown = OneTimeSecret::generate();
    let photographed = OneTimeSecret::generate();

    let (_, hello) = Joining::start(&device, &code(&laptop, &photographed), "phone");
    assert!(matches!(
        JoinRequest::read(&laptop, &shown, &hello),
        Err(PairingError::Rejected)
    ));
}

#[test]
fn two_pairings_never_share_a_secret() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    let pair_once = || {
        let (joining, hello) = Joining::start(&device, &code(&laptop, &secret), "phone");
        let (reply, _) = JoinRequest::read(&laptop, &secret, &hello)
            .unwrap()
            .accept("laptop");
        joining.finish(&reply).unwrap().secret
    };
    assert!(pair_once() != pair_once());
}

#[test]
fn long_names_are_cut_on_a_character_boundary() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    let long_name = "é".repeat(40);

    let (_, hello) = Joining::start(&device, &code(&laptop, &secret), &long_name);
    let request = JoinRequest::read(&laptop, &secret, &hello).unwrap();
    assert_eq!(request.device_name(), "é".repeat(32));
}

#[test]
fn a_description_rides_in_the_sealed_hello_and_an_old_hello_has_none() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    let description = br#"{"model":"SM-S938B","screen":{"width":1440,"height":3120}}"#;

    let (joining, hello) =
        Joining::start_described(&device, &code(&laptop, &secret), "Phone", description);
    assert!(
        !hello
            .windows(description.len())
            .any(|bytes| bytes == description)
    );
    let request = JoinRequest::read(&laptop, &secret, &hello).unwrap();
    assert_eq!(request.device_name(), "Phone");
    assert_eq!(request.device_description(), description);
    let (reply, _) = request.accept("laptop");
    assert_eq!(joining.finish(&reply).unwrap().peer_name, "laptop");

    let (_, old_hello) = Joining::start(&device, &code(&laptop, &secret), "Old phone");
    let old = JoinRequest::read(&laptop, &secret, &old_hello).unwrap();
    assert_eq!(old.device_name(), "Old phone");
    assert!(old.device_description().is_empty());
}

#[test]
fn an_oversized_description_is_left_out_and_a_name_stops_at_a_nul() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    let oversized = vec![b'x'; 3000];

    let (_, hello) =
        Joining::start_described(&device, &code(&laptop, &secret), "Tab\0{}", &oversized);
    let request = JoinRequest::read(&laptop, &secret, &hello).unwrap();
    assert_eq!(request.device_name(), "Tab");
    assert!(request.device_description().is_empty());
}

#[test]
fn a_hostile_name_has_control_and_bidi_characters_stripped_and_is_capped() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    // A tampered app could put control, newline and right-to-left-override characters in the
    // name to forge a convincing approval prompt, and make it arbitrarily long.
    let hostile = format!("Phone\u{202e}\r\nevil {}", "x".repeat(200));

    let (_, hello) = Joining::start(&device, &code(&laptop, &secret), &hostile);
    let request = JoinRequest::read(&laptop, &secret, &hello).unwrap();
    let shown = request.device_name();
    assert!(
        !shown.chars().any(char::is_control),
        "no control characters"
    );
    assert!(!shown.contains('\u{202e}'), "no bidi override");
    assert!(shown.chars().count() <= 64, "capped to 64 characters");
    assert!(shown.starts_with("Phone"));
}

#[test]
fn a_name_that_is_only_hidden_characters_is_rejected_rather_than_shown_blank() {
    let laptop = Identity::generate();
    let device = Identity::generate();
    let secret = OneTimeSecret::generate();
    // Zero-width space, byte-order mark, a bidi override and a soft hyphen: all invisible, so
    // the prompt would ask the user to approve a device with no name at all.
    let hidden = "\u{200b}\u{feff}\u{202e}\u{00ad}";

    let (_, hello) = Joining::start(&device, &code(&laptop, &secret), hidden);
    assert!(matches!(
        JoinRequest::read(&laptop, &secret, &hello),
        Err(PairingError::Malformed)
    ));
}

#[test]
fn a_pairing_code_survives_text() {
    let laptop = Identity::generate();
    let secret = OneTimeSecret::generate();
    let text = code(&laptop, &secret).to_string();
    let parsed: PairingCode = text.parse().unwrap();

    assert!(text.starts_with("mars-link:1:"));
    assert_eq!(parsed.laptop, laptop.public());
    assert!(parsed.secret == secret);
    let expected: Vec<SocketAddr> = code(&laptop, &secret).addresses;
    assert_eq!(parsed.addresses, expected);
    assert_eq!(parsed.group, code(&laptop, &secret).group);
}

#[test]
fn a_pairing_code_without_a_group_has_none() {
    let laptop = Identity::generate();
    let mut without = code(&laptop, &OneTimeSecret::generate());
    without.group = None;
    let parsed: PairingCode = without.to_string().parse().unwrap();
    assert_eq!(parsed.group, None);
    assert_eq!(parsed.addresses.len(), 2);
}

#[test]
fn a_cut_pairing_code_is_refused() {
    let laptop = Identity::generate();
    let text = code(&laptop, &OneTimeSecret::generate()).to_string();
    assert!(text[..40].parse::<PairingCode>().is_err());
    assert!("hello".parse::<PairingCode>().is_err());
}
