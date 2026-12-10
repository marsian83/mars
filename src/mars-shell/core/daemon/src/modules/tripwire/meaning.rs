#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    WholeComputer,
    WatchesYou,
    Limited,
}

impl Reach {
    #[must_use]
    pub(super) fn is_grave(self) -> bool {
        self != Reach::Limited
    }
}

const FULL_CONTROL_BY_CONTAINERS: &str =
    "Runs containers, which is full control of this computer without a password";
const ADMINISTRATOR: &str =
    "Administrator: changes the system and runs anything as root with your password";
const ALL_LOGS: &str = "Reads every system log, other people's activity included";

const KNOWN: [(&str, &str, Reach); 22] = [
    (
        "root",
        "Root's own group: full control of this computer",
        Reach::WholeComputer,
    ),
    ("wheel", ADMINISTRATOR, Reach::WholeComputer),
    ("sudo", ADMINISTRATOR, Reach::WholeComputer),
    ("docker", FULL_CONTROL_BY_CONTAINERS, Reach::WholeComputer),
    ("lxd", FULL_CONTROL_BY_CONTAINERS, Reach::WholeComputer),
    (
        "incus-admin",
        FULL_CONTROL_BY_CONTAINERS,
        Reach::WholeComputer,
    ),
    (
        "libvirt",
        "Runs virtual machines that can reach every disk: full control of this computer",
        Reach::WholeComputer,
    ),
    (
        "disk",
        "Reads and writes whole disks directly: full control of this computer",
        Reach::WholeComputer,
    ),
    (
        "input",
        "Reads every key you type, passwords included, and can type into any window",
        Reach::WholeComputer,
    ),
    (
        "video",
        "Uses cameras and the screen directly",
        Reach::WatchesYou,
    ),
    (
        "mars-camera",
        "Uses every camera directly, past the camera service",
        Reach::WatchesYou,
    ),
    (
        "audio",
        "Uses microphones and speakers directly, even while you are away",
        Reach::WatchesYou,
    ),
    ("adm", ALL_LOGS, Reach::WatchesYou),
    ("systemd-journal", ALL_LOGS, Reach::WatchesYou),
    (
        "wireshark",
        "Captures all network traffic",
        Reach::WatchesYou,
    ),
    (
        "kvm",
        "Runs virtual machines with the processor's help",
        Reach::Limited,
    ),
    ("network", "Changes Wi-Fi networks", Reach::Limited),
    (
        "rfkill",
        "Turns Wi-Fi and Bluetooth radios on and off",
        Reach::Limited,
    ),
    (
        "uucp",
        "Uses serial ports and the devices on them",
        Reach::Limited,
    ),
    ("lp", "Uses printers directly", Reach::Limited),
    ("tty", "Writes into other terminals", Reach::Limited),
    (
        "render",
        "Uses the graphics card for computing",
        Reach::Limited,
    ),
];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Meaning {
    pub(super) words: String,
    pub(super) reach: Reach,
}

#[must_use]
pub(super) fn of(group: &str) -> Meaning {
    match KNOWN.iter().find(|(name, _, _)| *name == group) {
        Some((_, words, reach)) => Meaning {
            words: (*words).to_string(),
            reach: *reach,
        },
        None => Meaning {
            words: format!("Whatever the group “{group}” may use on this computer"),
            reach: Reach::Limited,
        },
    }
}
