use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use mars_redaction::PrivateWords;
use serde_json::Value;
use zbus::Connection;

use super::super::name::Names;
use crate::util::bus_call::CallError;
use crate::util::{objmgr, sysfs, xdg};

const PASSWD: &str = "etc/passwd";
const PEOPLE: std::ops::RangeInclusive<u32> = 1000..=59999;
const SHORTEST_NAME: usize = 2;
const SHORTEST_NAME_PART_BYTES: usize = 3;
const SHORTEST_SERIAL: usize = 5;
const SERIAL_FILES: [(&str, &str); 4] = [
    ("sys/class/nvme", "serial"),
    ("sys/class/block", "device/serial"),
    ("sys/class/power_supply", "serial_number"),
    ("sys/bus/usb/devices", "serial"),
];
const SERVICE_ANSWERS_WITHIN: Duration = Duration::from_secs(2);
const PHONES: &str = "mars-link/pairs.json";
const PHONE_NAMES: [&str; 2] = ["/name", "/given_name"];
const PHONE_NETWORK: [&str; 1] = ["/direct_group/name"];
const NETWORKS_MADE_HERE: [&str; 2] = ["mars-link/group.json", "mars/hotspot.json"];
const OWN_NAME: [&str; 1] = ["/name"];
const OWN_LOGIN: [&str; 2] = ["USER", "LOGNAME"];
const IWD: &str = "net.connman.iwd";
const BLUEZ: &str = "org.bluez";
const ROOT: &str = "/";
const NETWORKS: [&str; 2] = ["net.connman.iwd.KnownNetwork", "net.connman.iwd.Network"];
const BLUETOOTH_NAMED: [&str; 2] = ["org.bluez.Adapter1", "org.bluez.Device1"];
const NAME_PROPERTIES: [&str; 2] = ["Name", "Alias"];

pub struct Gathered {
    pub words: PrivateWords,
    pub every_service_answered: bool,
}

pub async fn read(root: &Path) -> Gathered {
    let (wifi, devices) = match objmgr::system_bus().await {
        Ok(connection) => tokio::join!(
            names_at(&connection, IWD, &NETWORKS),
            names_at(&connection, BLUEZ, &BLUETOOTH_NAMED)
        ),
        Err(error) => {
            log::info!("about: names of networks and devices for a report: {error}");
            (None, None)
        }
    };
    let every_service_answered = wifi.is_some() && devices.is_some();
    let root = root.to_path_buf();
    let words = tokio::task::spawn_blocking(move || {
        let mut private = in_files(&root, &xdg::state(), &xdg::config());
        private
            .users
            .extend(OWN_LOGIN.iter().filter_map(|name| env::var(name).ok()));
        private.hosts.extend(hosts_in_the_log());
        private.wifi.extend(wifi.into_iter().flatten());
        private.devices.extend(devices.into_iter().flatten());
        with_every_spelling(private)
    })
    .await
    .expect("reading names from files never panics");
    Gathered {
        words,
        every_service_answered,
    }
}

async fn names_at(
    connection: &Connection,
    service: &str,
    interfaces: &[&str],
) -> Option<BTreeSet<String>> {
    let objects = objmgr::managed_objects(connection, service, ROOT);
    let error = match tokio::time::timeout(SERVICE_ANSWERS_WITHIN, objects).await {
        Ok(Ok(objects)) => return Some(names_among(&objects, interfaces)),
        Ok(Err(error)) => CallError::from(error),
        Err(_) => CallError::TimedOut(SERVICE_ANSWERS_WITHIN),
    };
    if error.is_not_running() {
        return Some(BTreeSet::new());
    }
    log::warn!("about: names {service} knows, for a report: {error}");
    error.is_denied().then(BTreeSet::new)
}

fn names_among(objects: &objmgr::Objects, interfaces: &[&str]) -> BTreeSet<String> {
    objects
        .values()
        .flat_map(|object| {
            interfaces
                .iter()
                .filter_map(|interface| object.get(*interface))
        })
        .flat_map(|found| {
            NAME_PROPERTIES
                .iter()
                .filter_map(|property| found.get(*property))
        })
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn hosts_in_the_log() -> Vec<String> {
    let listed = Command::new("journalctl")
        .args(["--field=_HOSTNAME", "--no-pager", "--quiet"])
        .output()
        .inspect_err(|error| log::info!("about: earlier names of this computer: {error}"))
        .map(|output| output.stdout)
        .unwrap_or_default();
    String::from_utf8_lossy(&listed)
        .lines()
        .map(str::to_string)
        .collect()
}

fn in_files(root: &Path, state: &Path, config: &Path) -> PrivateWords {
    let phones = kept_in(&state.join(PHONES));
    let made_here: Vec<Value> = [state, config]
        .iter()
        .zip(NETWORKS_MADE_HERE)
        .flat_map(|(folder, file)| kept_in(&folder.join(file)))
        .collect();
    let mut private = PrivateWords {
        hosts: hosts(Names::read(root)),
        serials: serials(root),
        devices: names_in(&phones, &PHONE_NAMES).collect(),
        wifi: names_in(&phones, &PHONE_NETWORK)
            .chain(names_in(&made_here, &OWN_NAME))
            .collect(),
        ..PrivateWords::default()
    };
    let passwd = fs::read_to_string(root.join(PASSWD)).unwrap_or_default();
    for (login, full_name) in people(&passwd) {
        private.users.insert(login.to_string());
        private.full_names.insert(full_name.to_string());
        private
            .full_names
            .insert(full_name.split_whitespace().collect());
        private.full_names.extend(
            full_name
                .split_whitespace()
                .filter(|part| part.len() >= SHORTEST_NAME_PART_BYTES)
                .map(str::to_string),
        );
    }
    private
}

fn people(passwd: &str) -> impl Iterator<Item = (&str, &str)> {
    passwd.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        let [login, _, uid, _, comment, ..] = fields[..] else {
            return None;
        };
        let full_name = comment.split(',').next().unwrap_or_default().trim();
        PEOPLE
            .contains(&uid.parse().ok()?)
            .then_some((login, full_name))
    })
}

fn hosts(names: Names) -> BTreeSet<String> {
    [names.pretty, names.network, names.current]
        .into_iter()
        .flatten()
        .flat_map(|name| {
            let first_label = name.split('.').next().map(str::to_string);
            [Some(name), first_label]
        })
        .flatten()
        .collect()
}

fn serials(root: &Path) -> BTreeSet<String> {
    SERIAL_FILES
        .iter()
        .flat_map(|(folder, file)| {
            sysfs::sorted_entries(&root.join(folder))
                .into_iter()
                .map(move |device: PathBuf| device.join(file))
        })
        .filter_map(|file| sysfs::text(&file))
        .filter(|serial| is_a_serial(serial))
        .collect()
}

fn is_a_serial(text: &str) -> bool {
    text.len() >= SHORTEST_SERIAL
        && !text.contains(':')
        && text.bytes().any(|byte| byte.is_ascii_digit())
        && !text.bytes().all(|byte| byte == b'0')
}

fn kept_in(file: &Path) -> Vec<Value> {
    let kept = fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    match kept {
        Some(Value::Array(entries)) => entries,
        Some(entry) => vec![entry],
        None => Vec::new(),
    }
}

fn names_in(entries: &[Value], places: &[&str]) -> impl Iterator<Item = String> {
    entries
        .iter()
        .flat_map(|entry| places.iter().filter_map(|place| entry.pointer(place)))
        .filter_map(Value::as_str)
        .map(str::to_string)
}

fn with_every_spelling(mut private: PrivateWords) -> PrivateWords {
    let in_hex: Vec<String> = private.wifi.iter().map(|name| hex(name)).collect();
    private.wifi.extend(in_hex);
    for names in [
        &mut private.users,
        &mut private.full_names,
        &mut private.hosts,
        &mut private.wifi,
        &mut private.devices,
    ] {
        names.retain(|name| name.trim().chars().count() >= SHORTEST_NAME);
    }
    private
}

fn hex(name: &str) -> String {
    name.bytes().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("writing to a String never fails");
        hex
    })
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use mars_redaction::Redaction;
    use serde_json::json;

    use super::super::KEPT_WORDS;
    use super::*;

    const FILES: [(&str, &str); 10] = [
        (
            PASSWD,
            "root:x:0:0::/root:/bin/bash\n\
             alice:x:1000:1000:Alice Example,Room 2:/home/alice:/bin/zsh\n\
             b:x:1001:1001::/home/b:/bin/zsh\n\
             taro:x:1002:1002:田中 太郎:/home/taro:/bin/zsh\n\
             nobody:x:65534:65534:Kernel Overflow User:/:/usr/bin/nologin\n",
        ),
        ("etc/machine-info", "PRETTY_HOSTNAME=\"Study Desk\"\n"),
        ("etc/hostname", "study-desk.example.org\n"),
        ("proc/sys/kernel/hostname", "study-desk\n"),
        ("sys/class/nvme/nvme0/serial", "S5GXNX0T123456  \n"),
        ("sys/class/power_supply/BAT0/serial_number", "00000\n"),
        ("sys/bus/usb/devices/usb1/serial", "0000:00:14.0\n"),
        (
            "state/mars-link/pairs.json",
            "[{\"key\": \"k\", \"name\": \"SM-0000X\", \"given_name\": \"Pocket Rocket\", \
             \"direct_group\": {\"name\": \"DIRECT-ab-Pocket\"}}]",
        ),
        ("state/mars-link/group.json", "{\"name\": \"DIRECT-xy\"}"),
        ("config/mars/hotspot.json", "{\"name\": \"Alice Shares\"}"),
    ];

    fn private_words_in_files(name: &str) -> PrivateWords {
        let root = env::temp_dir().join(format!("about-private-{name}-{}", process::id()));
        for (file, text) in FILES {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), text).unwrap();
        }
        let private = in_files(&root, &root.join("state"), &root.join("config"));
        fs::remove_dir_all(&root).unwrap();
        private
    }

    fn services() -> objmgr::Objects {
        serde_json::from_value(json!({
            "/network/1": {"net.connman.iwd.KnownNetwork": {"Name": "Corner Cafe 5G"}},
            "/network/2": {"net.connman.iwd.Network": {"Name": "Next Door's Wi-Fi"}},
            "/radio": {"org.bluez.Adapter1": {"Name": "study-desk", "Alias": "Alice's Big PC"}},
            "/radio/1": {"org.bluez.Device1": {"Name": "Headset 70", "Alias": "Bob's Headset"}},
            "/radio/2": {"org.bluez.Device1": {"Alias": "Charlie-Watch_2"}},
        }))
        .unwrap()
    }

    #[test]
    fn names_come_from_people_the_computer_its_parts_and_paired_phones() {
        let private = with_every_spelling(private_words_in_files("files"));
        let redaction = Redaction::new(&private, KEPT_WORDS);
        assert_eq!(
            redaction.redact(
                "Alice's files on Study Desk (study-desk.example.org, study-desk) by alice, \
                 disk S5GXNX0T123456, Pocket Rocket over DIRECT-xy =4449524543542d7879"
            ),
            "<user>'s files on <host> (<host>, <host>) by <user>, \
             disk <serial>, <device> over <wifi> =<wifi>"
        );
        assert_eq!(
            redaction.redact("/home/alice/notes.txt by Example"),
            "/home/<user>/notes.txt by <name>"
        );
        assert_eq!(
            redaction.redact("root and the Kernel User on 0000:00:14.0: b, 00000"),
            "root and the Kernel User on 0000:00:14.0: b, 00000"
        );
    }

    #[test]
    fn every_private_name_a_person_types_is_hidden() {
        let mut private = private_words_in_files("typed");
        private.wifi.extend(names_among(&services(), &NETWORKS));
        private
            .devices
            .extend(names_among(&services(), &BLUETOOTH_NAMED));
        let redaction = Redaction::new(&with_every_spelling(private), KEPT_WORDS);
        for typed in [
            "alice",
            "Alice Example",
            "Alice",
            "Example",
            "Study Desk",
            "study-desk",
            "study-desk.example.org",
            "Corner Cafe 5G",
            "Next Door's Wi-Fi",
            "DIRECT-xy",
            "DIRECT-ab-Pocket",
            "Alice Shares",
            "AliceExample",
            "田中 太郎",
            "田中太郎",
            "太郎",
            "SM-0000X",
            "Alice's Big PC",
            "Headset 70",
            "Bob's Headset",
            "Charlie-Watch_2",
            "Pocket Rocket",
            "S5GXNX0T123456",
            "02:00:5e:10:00:01",
            "192.0.2.7",
            "2001:db8::7",
            "::ffff:192.0.2.7",
            "alice@example.org",
        ] {
            let said = redaction.redact(&format!("seen {typed} here"));
            assert!(
                said.starts_with("seen <") && said.ends_with("> here") && !said.contains(typed),
                "{typed}: {said}"
            );
        }
    }
}
