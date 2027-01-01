use std::collections::BTreeSet;
use std::sync::Arc;

use rustix::net::{self, AddressFamily, SendFlags, SocketFlags, SocketType};
use tokio::time;

use super::super::Drivers;
use super::super::back_notice::{self, BackChange, BackNotice};
use super::super::notice;
use super::super::offer_notes::{Look, LookFailed, fresh_look, look_and_offer};
use super::super::trial_file::Off;
use super::super::watches;
use super::*;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Host, Module};
use crate::options::{Options, Profile};
use crate::util::uevent::Uevents;

const CAMERA: &str = "acpi:OVTI08F4";
const PROMPT: Duration = Duration::from_secs(2);

impl Machine {
    fn places(&self) -> Places {
        Places::under(self.root.clone())
    }

    fn look(&self, known: &BTreeSet<String>) -> Look {
        fresh_look(&self.places(), Kept::default(), known).unwrap()
    }

    fn offered_now(&self) -> Vec<String> {
        offered_ids(&self.look(&BTreeSet::new()))
    }

    fn shown(&self, look: &Look) {
        let ids: BTreeSet<String> = look
            .offers
            .iter()
            .map(|offer| offer.device_id.clone())
            .collect();
        self.places()
            .offered_record()
            .remember(&look.offered_before, &ids)
            .unwrap();
    }
}

fn offered_ids(look: &Look) -> Vec<String> {
    look.offers
        .iter()
        .map(|offer| offer.device_id.clone())
        .collect()
}

#[test]
fn a_reader_seen_for_the_first_time_is_offered_its_driver_once() {
    let machine = reader_laptop("offer-once", false);
    let first = machine.look(&BTreeSet::new());
    assert_eq!(offered_ids(&first), [EGIS]);
    let offer = &first.offers[0];
    let note = notice::offer_note(&offer.device_id, &offer.device_name);
    assert_eq!(
        note["summary"],
        json!("A driver is available for your Egis fingerprint reader")
    );
    assert_eq!(note["key"], json!("mars-drivers-offer-usb:1c7a:05a5"));
    assert_eq!(note["actions"][0], json!(["default", "Open"]));
    assert_eq!(note["answer_to"], json!("drivers.note_answered"));

    machine.shown(&first);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn the_record_of_what_was_offered_outlives_a_restart() {
    let machine = reader_laptop("offer-restart", false);
    machine.shown(&machine.look(&BTreeSet::new()));
    let restarted = Places::under(machine.root.clone());
    assert_eq!(
        restarted.offered_record().read().unwrap(),
        BTreeSet::from([EGIS.to_string()])
    );
    let again = fresh_look(&restarted, Kept::default(), &BTreeSet::new()).unwrap();
    assert!(again.offers.is_empty());
}

#[test]
fn a_reader_plugged_in_later_is_offered_its_driver() {
    let machine = Machine::new("offer-hotplug");
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.usb("1-1", "046d", "c52b");
    machine.known_readers(false);
    machine.catalog(SHIPPED_CATALOG, 100, &[egis_entry("egis-sdcp")]);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.94.100-2")]);
    let at_login = machine.look(&BTreeSet::new());
    assert!(at_login.offers.is_empty());
    assert!(at_login.unoffered_here.is_empty());

    machine.usb("3-6", "1c7a", "05a5");
    machine.usb_interface("3-6", "1.0", None);
    let plugged = machine.look(&at_login.unoffered_here);
    assert_eq!(offered_ids(&plugged), [EGIS]);
}

#[test]
fn a_device_already_looked_at_is_not_read_again_when_something_else_is_plugged_in() {
    let machine = reader_laptop("offer-known", false);
    let first = machine.look(&BTreeSet::new());
    assert_eq!(first.unoffered_here, BTreeSet::from([EGIS.to_string()]));
    let again = machine.look(&first.unoffered_here);
    assert!(again.offers.is_empty());
    assert!(again.kept.is_none());
}

#[test]
fn a_fetched_catalog_that_newly_names_an_attached_device_offers_its_driver() {
    let machine = reader_laptop("offer-catalog", false);
    machine.catalog(SHIPPED_CATALOG, 100, &[]);
    let before = machine.look(&BTreeSet::new());
    assert!(before.offers.is_empty());

    machine.catalog(FETCHED_CATALOG, 200, &[egis_entry("egis-sdcp")]);
    assert_eq!(machine.offered_now(), [EGIS]);
}

#[test]
fn an_installed_driver_is_not_offered() {
    let machine = reader_laptop("offer-installed", false);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_retired_driver_is_not_offered() {
    let machine = reader_laptop("offer-retired", false);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry_from("egis-sdcp", "1.96.0")],
    );
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.96.0-1")]);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_device_a_system_update_brings_support_for_is_not_offered_a_driver() {
    let machine = reader_laptop("offer-update-note", false);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry_from("egis-sdcp", "1.96.0")],
    );
    machine.package_at("libfprint", "1.94.100-2", BOOTED_AT - 600);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.96.0-1")]);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_reader_the_standard_driver_supports_is_not_offered_a_driver() {
    let machine = reader_laptop("offer-stock", true);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_card_nvidia_makes_a_driver_for_is_offered_it_once() {
    let machine = hybrid_laptop("offer-nvidia", &[("7.3.6-arch1-1", "linux")]);
    let first = machine.look(&BTreeSet::new());
    assert_eq!(offered_ids(&first), [nvidia_id()]);
    machine.shown(&first);
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_card_with_no_driver_to_install_is_not_offered_one() {
    let pascal = Machine::new("offer-pascal");
    pascal.pci(LAPTOP_NVIDIA, DISPLAY, ("10de", "1c8d"), Some("nouveau"));
    pascal.kernel("7.3.6-arch1-1", "linux");
    pascal.running("7.3.6-arch1-1", "");
    assert!(pascal.offered_now().is_empty());

    let locked = hybrid_laptop("offer-locked", &[("7.3.6-arch1-1", "linux")]);
    locked.file(
        "sys/kernel/security/lockdown",
        "none [integrity] confidentiality\n",
    );
    assert!(locked.offered_now().is_empty());
}

#[test]
fn a_card_with_a_driver_from_elsewhere_is_not_offered_another() {
    for off in [None, Some("no_module"), Some("by_hand")] {
        let machine = hybrid_laptop("offer-elsewhere", &[("7.3.6-arch1-1", "linux")]);
        machine.nvidia_580_from_the_aur();
        if let Some(why) = off {
            machine.file(
                "var/lib/mars-drivers/off",
                &format!("why={why}\nkernel=7.3.6-arch1-1\nat=1\n"),
            );
        }
        assert!(machine.offered_now().is_empty(), "{off:?}");
    }
}

#[test]
fn nvidias_driver_missing_for_one_kernel_is_not_a_new_offer() {
    let machine = hybrid_laptop(
        "offer-rest",
        &[("7.3.6-arch1-1", "linux"), ("6.12.9-1-lts", "linux-lts")],
    );
    machine.package("nvidia-open", BOOTED_AT - 60);
    assert_eq!(
        choice(&machine.page(), &nvidia_id(), "rest")["action"],
        json!("install")
    );
    assert!(machine.offered_now().is_empty());
}

#[tokio::test]
async fn going_back_from_a_driver_installed_on_the_page_brings_no_offer_of_it() {
    let machine = hybrid_laptop("offer-went-back", &[("7.3.6-arch1-1", "linux")]);
    machine.package("nvidia-open", BOOTED_AT - 60);
    let hub = notify_refusing(None);
    let look = offered_with(&hub, &machine, &BTreeSet::new()).await;
    assert!(look.offers.is_empty());
    fs::remove_dir_all(machine.root.join("var/lib/pacman/local/nvidia-open-1.0-1")).unwrap();
    assert!(machine.offered_now().is_empty());
}

#[test]
fn a_wifi_card_only_broadcoms_driver_runs_is_offered_it() {
    let machine = Machine::new("offer-broadcom");
    machine.pci("0000:02:00.0", WIRELESS, ("14e4", "43a0"), None);
    machine.pci("0000:03:00.0", WIRELESS, ("14e4", "4433"), Some("brcmfmac"));
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    assert_eq!(machine.offered_now(), ["pci:0000:02:00.0"]);
}

#[test]
fn missing_processor_fixes_are_not_offered_as_a_driver() {
    let machine = hybrid_laptop("offer-microcode", &[("7.3.6-arch1-1", "linux")]);
    fs::remove_dir_all(machine.root.join("var/lib/pacman/local/intel-ucode-1.0-1")).unwrap();
    assert_eq!(
        choice(&machine.page(), "cpu", "microcode")["action"],
        json!("install")
    );
    assert_eq!(machine.offered_now(), [nvidia_id()]);
}

struct FakeNotify;

impl Module for FakeNotify {
    fn id(&self) -> &'static str {
        "notify"
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(std::future::pending())
    }
}

fn options() -> Options {
    Options {
        profile: Profile::Test,
        dir: PathBuf::new(),
        socket: PathBuf::new(),
        front: PathBuf::new(),
        pidfile: PathBuf::new(),
        observe: false,
        allow: BTreeSet::new(),
        modules: None,
        die_with_parent: false,
        stall_check: Duration::from_secs(1),
    }
}

fn notify_refusing(refused_key: Option<String>) -> Hub {
    let hub = Hub::new(&options());
    let fake: Arc<dyn Module> = Arc::new(FakeNotify);
    hub.declare_module(&fake);
    let mailbox = hub.mailbox("notify").unwrap();
    tokio::spawn(async move {
        loop {
            let cmd = mailbox.recv().await;
            if refused_key.as_deref() == cmd.args["key"].as_str() {
                cmd.reply.err(CmdError::new("busy", "full".to_string()));
            } else {
                cmd.reply.ok(json!({"id": 1}));
            }
        }
    });
    hub
}

fn drivers_beside_notify() -> (Hub, Ctx) {
    let hub = Hub::new(&options());
    for module in [Arc::new(FakeNotify) as Arc<dyn Module>, Arc::new(Drivers)] {
        hub.declare_module(&module);
    }
    let host = Host {
        hub: hub.clone(),
        opts: Arc::new(options()),
    };
    let ctx = Ctx::new("drivers", &host, hub.mailbox("drivers").unwrap());
    (hub, ctx)
}

fn offer_key(device_id: &str) -> String {
    notice::offer_note(device_id, "")["key"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn offered_with(hub: &Hub, machine: &Machine, known: &BTreeSet<String>) -> Look {
    look_and_offer(
        Some(hub.clone()),
        machine.places(),
        Kept::default(),
        known.clone(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_driver_offer_is_remembered_once_notify_took_the_note() {
    let machine = reader_laptop("offer-taken", false);
    let hub = notify_refusing(None);
    let look = offered_with(&hub, &machine, &BTreeSet::new()).await;
    assert_eq!(offered_ids(&look), [EGIS]);
    assert_eq!(
        machine.places().offered_record().read().unwrap(),
        BTreeSet::from([EGIS.to_string()])
    );
}

#[tokio::test]
async fn a_note_notify_could_not_take_is_offered_again_on_the_next_look() {
    let machine = reader_laptop("offer-refused", false);
    let hub = notify_refusing(Some(offer_key(EGIS)));
    let first = offered_with(&hub, &machine, &BTreeSet::new()).await;
    assert_eq!(offered_ids(&first), [EGIS]);
    assert!(machine.places().offered_record().read().unwrap().is_empty());
    assert!(first.unoffered_here.is_empty());
    assert_eq!(offered_ids(&machine.look(&first.unoffered_here)), [EGIS]);
}

#[tokio::test]
async fn notes_notify_took_are_remembered_when_another_one_fails() {
    let machine = reader_laptop("offer-one-fails", false);
    machine.acpi("OVTI08F4:00", "OVTI08F4", "15");
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[
            egis_entry("egis-sdcp"),
            camera_entry("ipu7", "acpi = [\"OVTI08F4\"]", "ov08x40"),
        ],
    );
    machine.repo(&[
        (EGIS_PACKAGE, "1.94.100-1"),
        ("libfprint", "1.94.100-2"),
        ("mars-camera", "1.0-1"),
    ]);
    let hub = notify_refusing(Some(offer_key(CAMERA)));
    let look = offered_with(&hub, &machine, &BTreeSet::new()).await;
    assert_eq!(look.offers.len(), 2);
    assert_eq!(
        machine.places().offered_record().read().unwrap(),
        BTreeSet::from([EGIS.to_string()])
    );
    assert!(!look.unoffered_here.contains(CAMERA));
    assert_eq!(offered_ids(&machine.look(&look.unoffered_here)), [CAMERA]);
}

#[tokio::test]
async fn a_record_that_can_not_be_read_offers_nothing_and_is_left_as_it_is() {
    let machine = reader_laptop("offer-unreadable", false);
    let record = machine.places().offered_record().path().to_path_buf();
    fs::create_dir_all(&record).unwrap();
    let hub = notify_refusing(None);
    let looked = look_and_offer(
        Some(hub),
        machine.places(),
        Kept::default(),
        BTreeSet::new(),
    )
    .await;
    assert!(matches!(looked, Err(LookFailed::Record(_))));
    assert!(record.is_dir());
}

#[tokio::test]
async fn a_pci_device_added_with_no_driver_to_bind_is_a_device_change() {
    let (sender, receiver) = net::socketpair(
        AddressFamily::UNIX,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC,
        None,
    )
    .unwrap();
    let uevents = Uevents::from_socket(receiver).unwrap();
    net::send(
        &sender,
        b"add@/devices/pci0000:00/0000:00:05.0\0ACTION=add\0SUBSYSTEM=pci\0",
        SendFlags::empty(),
    )
    .unwrap();
    time::timeout(PROMPT, watches::next_device_change(Some(&uevents)))
        .await
        .expect("a PCI device added is seen")
        .unwrap();
}

#[test]
fn going_back_is_said_for_an_unkept_driver_and_taken_down_when_it_is_tried_again() {
    let off = |why: &str| Off::parse(&format!("why={why}\nat=5\n")).unwrap();
    let mut back = BackNotice::default();
    assert_eq!(back.change(Some(&off("by_hand"))), None);
    let Some(BackChange::Tell { at, note }) = back.change(Some(&off("unkept"))) else {
        panic!("an unkept driver going back is said");
    };
    assert_eq!(at, 5);
    assert_eq!(note["summary"], json!("Back on the built-in driver"));
    assert_eq!(back.change(Some(&off("unkept"))), None);
    assert_eq!(back.change(None), Some(BackChange::Withdraw));
    assert_eq!(back.change(None), None);
}

#[tokio::test]
async fn going_back_is_remembered_once_notify_took_the_note() {
    let machine = Machine::new("back-told");
    let record = || machine.places().back_record().read().unwrap();
    let note = notice::back_note(OffReason::Unkept).unwrap();
    assert_eq!(note["urgency"], json!(2));
    let refusing = notify_refusing(Some(notice::BACK_KEY.to_string()));
    back_notice::tell_once(refusing, machine.places(), 5, note.clone()).await;
    assert!(record().is_empty());

    let taking = notify_refusing(None);
    back_notice::tell_once(taking, machine.places(), 5, note).await;
    assert_eq!(record(), BTreeSet::from(["5".to_string()]));
}

#[tokio::test]
async fn notes_on_a_trial_and_on_going_back_wait_for_a_notify_that_starts_later() {
    let machine = trying_nvidia("notes-refused", "nvidia", 1);
    machine.file("var/lib/mars-drivers/off", "why=unkept\nat=5\n");
    let (hub, ctx) = drivers_beside_notify();
    let notify = hub.mailbox("notify").unwrap();
    let mut notes = TrialNotice::default();
    notes.publish(&ctx, &machine.places()).await;
    let mut posted = BTreeSet::new();
    for _ in 0..2 {
        let cmd = time::timeout(PROMPT, notify.recv())
            .await
            .expect("the note is posted");
        assert_eq!(cmd.verb, "notify.post");
        posted.insert(cmd.args["key"].as_str().unwrap().to_string());
        cmd.reply.ok(json!({"id": 1}));
    }
    assert_eq!(
        posted,
        BTreeSet::from([notice::KEY.to_string(), notice::BACK_KEY.to_string()])
    );
}

#[tokio::test]
async fn a_note_told_before_notify_runs_is_taken_back_when_it_no_longer_holds() {
    let machine = trying_nvidia("notes-dropped", "nvidia", 1);
    machine.file("var/lib/mars-drivers/off", "why=unkept\nat=5\n");
    let (hub, ctx) = drivers_beside_notify();
    let notify = hub.mailbox("notify").unwrap();
    let mut notes = TrialNotice::default();
    notes.publish(&ctx, &machine.places()).await;
    fs::remove_file(machine.root.join("var/lib/mars-drivers/off")).unwrap();
    notes.publish(&ctx, &machine.places()).await;
    let told = notify.drain();
    let last_said_of = |key: &str| {
        let about = told.iter().rfind(|cmd| cmd.args["key"] == key);
        about.map(|cmd| cmd.verb.as_str())
    };
    assert_eq!(last_said_of(notice::KEY), Some("notify.post"));
    assert_eq!(last_said_of(notice::BACK_KEY), Some("notify.withdraw"));
}
