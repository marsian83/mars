
use std::env;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write as IoWrite;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process;
use std::thread;

use serde_json::json;

use super::*;

fn cafe() -> SavedNetwork {
    SavedNetwork::of("Café ☕", "psk")
}

fn socket_for(case: &str) -> PathBuf {
    env::temp_dir().join(format!("mars-wifi-network-{}-{case}", process::id()))
}

fn helper_answering<T>(
    case: &str,
    answer: &'static str,
    ask: impl FnOnce(&RootHalf) -> T,
) -> (String, T) {
    let socket = socket_for(case);
    fs::remove_file(&socket).ok();
    let listener = UnixListener::bind(&socket).unwrap();
    let heard = thread::spawn(move || {
        let (mut caller, _) = listener.accept().unwrap();
        let mut request = String::new();
        BufReader::new(&caller).read_line(&mut request).unwrap();
        caller.write_all(answer.as_bytes()).unwrap();
        request
    });
    let asked = ask(&RootHalf {
        socket: socket.clone(),
    });
    fs::remove_file(&socket).unwrap();
    (heard.join().unwrap(), asked)
}

fn change_heard(case: &str, change: &Change) -> String {
    let (heard, outcome) = helper_answering(case, "ok\n", |root| root.change(&cafe(), change));
    assert!(outcome.is_ok());
    heard
}

fn not_there(root_path: &Path) -> RootHalf {
    fs::remove_file(root_path).ok();
    RootHalf {
        socket: root_path.to_path_buf(),
    }
}

#[test]
fn a_manual_address_names_the_network_by_the_hex_of_its_bytes() {
    let change = Change::ip(&json!({
        "manual": true, "address": " 192.168.1.50 ", "mask": "255.255.255.0",
        "router": "192.168.1.1",
    }))
    .unwrap();
    assert_eq!(
        change_heard("ip-manual", &change),
        "ip manual 436166c3a920e29895 psk 192.168.1.50 255.255.255.0 192.168.1.1\n"
    );
}

#[test]
fn automatic_settings_carry_no_values() {
    let ip = Change::ip(&json!({"manual": false, "address": "ignored"})).unwrap();
    assert_eq!(
        change_heard("ip-auto", &ip),
        "ip auto 436166c3a920e29895 psk\n"
    );
    let dns = Change::dns(&json!({"manual": false})).unwrap();
    assert_eq!(
        change_heard("dns-auto", &dns),
        "dns auto 436166c3a920e29895 psk\n"
    );
}

#[test]
fn manual_servers_follow_the_network() {
    let dns =
        Change::dns(&json!({"manual": true, "servers": ["1.1.1.1", "2606:4700::1111"]})).unwrap();
    assert_eq!(
        change_heard("dns-manual", &dns),
        "dns manual 436166c3a920e29895 psk 1.1.1.1 2606:4700::1111\n"
    );
}

#[test]
fn the_switch_asks_for_a_private_or_the_real_address() {
    let private = Change::address(&json!({"on": true})).unwrap();
    assert_eq!(
        change_heard("private", &private),
        "address private 436166c3a920e29895 psk\n"
    );
    let real = Change::address(&json!({"on": false})).unwrap();
    assert_eq!(
        change_heard("real", &real),
        "address real 436166c3a920e29895 psk\n"
    );
    assert_eq!(private.takes_effect(), TakesEffect::AtNextJoin);
    assert_eq!(real.takes_effect(), TakesEffect::AtNextJoin);
}

#[test]
fn a_value_a_person_typed_wrong_is_refused_in_words() {
    let spaced = Change::ip(&json!({
        "manual": true, "address": "192.168.1.50 1.1.1.1", "mask": "255.255.255.0",
        "router": "192.168.1.1",
    }))
    .unwrap_err();
    assert_eq!((spaced.code, spaced.msg.as_str()), ("failed", SPACED));
    let broken = Change::dns(&json!({"manual": true, "servers": ["1.1.1.1\ndns auto"]}));
    assert_eq!(broken.unwrap_err().msg, SPACED);
    let empty =
        Change::ip(&json!({"manual": true, "address": "", "mask": "", "router": ""})).unwrap_err();
    assert_eq!(
        (empty.code, empty.msg.as_str()),
        ("failed", "Fill in the IP address.")
    );
    let none = Change::dns(&json!({"manual": true, "servers": []})).unwrap_err();
    assert_eq!((none.code, none.msg.as_str()), ("failed", NO_SERVERS));
}

#[test]
fn a_malformed_command_is_a_bad_request() {
    let unflagged = Change::ip(&json!({"manual": "yes"}));
    assert_eq!(unflagged.unwrap_err().code, "bad_request");
    let unlisted = Change::dns(&json!({"manual": true, "servers": "1.1.1.1"}));
    assert_eq!(unlisted.unwrap_err().code, "bad_request");
}

#[test]
fn the_status_reads_with_how_many_servers_the_helper_takes() {
    let (heard, read) = helper_answering(
        "status",
        "ok {\"saved\": true, \"private\": false, \"has_password\": true, \"managed\": true, \
             \"ip\": {\"manual\": true, \"address\": \"192.168.1.50\", \"mask\": \"255.255.255.0\", \
             \"router\": \"192.168.1.1\"}, \"dns\": {\"manual\": false, \"servers\": [], \
             \"max\": 4}}\n",
        |root| root.settings(&cafe()),
    );
    assert_eq!(heard, "status 436166c3a920e29895 psk\n");
    let expected = NetworkSettings {
        private: false,
        has_password: true,
        managed: true,
        ip: Addressing {
            manual: true,
            address: "192.168.1.50".into(),
            mask: "255.255.255.0".into(),
            router: "192.168.1.1".into(),
        },
        dns: Resolving {
            manual: false,
            servers: Vec::new(),
            max: 4,
        },
    };
    assert_eq!(read.unwrap(), expected);
}

#[test]
fn a_helper_that_is_not_set_up_is_unread_for_good() {
    let root = not_there(&socket_for("missing"));
    let read = root.settings(&cafe()).unwrap_err();
    assert!(matches!(read, Unread::ForGood(_)));
    assert_eq!(read.error().code, "unavailable");
}

#[test]
fn a_denied_status_is_unread_for_good_and_silence_for_now() {
    let (_, denied) = helper_answering("status-denied", "denied\n", |root| root.settings(&cafe()));
    assert!(matches!(denied, Err(Unread::ForGood(error)) if error.code == "denied"));
    let (_, silent) = helper_answering("status-silent", "", |root| root.settings(&cafe()));
    assert!(matches!(silent, Err(Unread::ForNow(_))));
}

#[test]
fn the_helpers_reason_is_the_failure_and_denied_is_a_denial() {
    let ip = Change::AutomaticIp;
    let (_, refused) = helper_answering("refused", "The router isn't in that subnet.\n", |root| {
        root.change(&cafe(), &ip)
    });
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, "failed");
    assert_eq!(refused.msg, "The router isn't in that subnet.");
    let (_, denied) = helper_answering("denied", "denied\n", |root| root.password(&cafe()));
    assert_eq!(denied.unwrap_err().code, "denied");
}

#[test]
fn a_misformed_password_answer_never_carries_the_password() {
    for (case, answer) in [
        ("password-bare", "hunter2\n"),
        ("password-unwrapped", "ok \"hunter2\"\n"),
        ("password-unnamed", "ok {\"passphrase\": \"hunter2\"}\n"),
    ] {
        let (_, password) = helper_answering(case, answer, |root| root.password(&cafe()));
        let error = password.unwrap_err();
        assert_eq!(error.code, "failed", "{case}");
        assert!(!error.msg.contains("hunter2"), "{case}");
        assert!(!format!("{:?}", error.detail).contains("hunter2"), "{case}");
    }
}

#[test]
fn the_saved_password_is_told() {
    let (heard, password) =
        helper_answering("password", "ok {\"password\": \"p;w d\"}\n", |root| {
            root.password(&cafe())
        });
    assert_eq!(heard, "password 436166c3a920e29895 psk\n");
    assert_eq!(password.unwrap(), "p;w d");
}
