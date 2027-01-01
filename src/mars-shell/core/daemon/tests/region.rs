#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::Mutex;
use std::thread;

use common::Bus;
use common::BusKind;
use common::Core;
use common::LONG_WAIT;
use common::remove_dir_if_present;
use common::timedate;
use common::timedate::Clock;
use common::timedate::Told;
use common::until;
use jiff::Timestamp;
use jiff::ToSpan;
use jiff::tz::TimeZone;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::Value;
use serde_json::json;
use tokio::runtime::Runtime;
use zbus::Connection;

const TOPIC: &str = "region";
const PAGE: &str = "region.page";
const CHECKED_AT: u64 = 1_766_620_800;
const CALENDAR_LINK: &str = "https://example.org/work.ics";
const CALENDAR_CACHE_NAME: &str = "e1b5faa84375e5c0c273c282.ics";
const SUPPORTED: &str = "de_DE.UTF-8 UTF-8\nde_DE ISO-8859-1\nen_IN UTF-8\nen_US.UTF-8 UTF-8\n";
const LAYOUTS: &str = r#"<?xml version="1.0"?><xkbConfigRegistry><layoutList>
<layout><configItem><name>de</name><description>German</description>
<countryList><iso3166Id>DE</iso3166Id></countryList>
<languageList><iso639Id>deu</iso639Id></languageList></configItem></layout>
</layoutList></xkbConfigRegistry>"#;

struct Machine {
    root: PathBuf,
    bus: Bus,
    runtime: Runtime,
    told: &'static Mutex<Told>,
    served: Connection,
}

fn locale(names: (&str, &str), own: (&str, &str, &str), dates: &str, height: &str) -> String {
    let (language, territory) = names;
    let (own_language, own_territory, term) = own;
    format!(
        "LC_IDENTIFICATION\nlanguage \"{language}\"\nterritory \"{territory}\"\nEND LC_IDENTIFICATION\n\
         LC_TIME\n{dates}\nEND LC_TIME\nLC_ADDRESS\nlang_name \"{own_language}\"\n\
         country_name \"{own_territory}\"\nlang_term \"{term}\"\nEND LC_ADDRESS\n\
         LC_PAPER\nheight {height}\nEND LC_PAPER\n"
    )
}

fn write_locale_sources(root: &Path) {
    let american = "d_fmt \"%m//%d//%Y\"\ndate_fmt \"%a %b %e\"\nweek 7;19971130;1";
    let european =
        "d_fmt \"%d.%m.%Y\"\ndate_fmt \"%a %-d. %b\"\nweek 7;19971130;4\nfirst_weekday 2";
    for (id, text) in [
        (
            "en_US",
            locale(
                ("English", "United States"),
                ("English", "United States", "eng"),
                american,
                "279",
            ),
        ),
        (
            "en_IN",
            locale(
                ("English", "India"),
                ("English", "India", "eng"),
                european,
                "297",
            ),
        ),
        (
            "de_DE",
            locale(
                ("German", "Germany"),
                ("Deutsch", "Deutschland", "deu"),
                european,
                "297",
            ),
        ),
    ] {
        fs::write(root.join("usr/share/i18n/locales").join(id), text).unwrap();
    }
}

impl Machine {
    fn new(case: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-core-region-{case}-{}", process::id()));
        remove_dir_if_present(&root);
        for folder in [
            "etc",
            "run/mars",
            "config/mars",
            "usr/share/i18n/locales",
            "usr/share/X11/xkb/rules",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        symlink(
            "../usr/share/zoneinfo/Asia/Kolkata",
            root.join("etc/localtime"),
        )
        .unwrap();
        fs::write(root.join("etc/locale.conf"), "LANG=en_US.UTF-8\n").unwrap();
        fs::write(root.join("usr/share/i18n/SUPPORTED"), SUPPORTED).unwrap();
        fs::write(root.join("usr/share/X11/xkb/rules/evdev.xml"), LAYOUTS).unwrap();
        write_locale_sources(&root);
        let bus = Bus::start(BusKind::System);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let told: &'static Mutex<Told> = Box::leak(Box::default());
        let clock = Clock {
            time_zone: "Asia/Kolkata".to_string(),
            network_time: true,
            hardware_clock_is_local: false,
            told,
        };
        let conf = root.join("etc/locale.conf");
        let served = runtime.block_on(timedate::serve(
            &bus.address,
            clock,
            CHECKED_AT * 1_000_000,
            conf,
        ));
        Machine {
            root,
            bus,
            runtime,
            told,
            served,
        }
    }

    fn makes_locales(&self) {
        let listener = UnixListener::bind(self.root.join("run/mars/locale.sock")).unwrap();
        thread::spawn(move || {
            for caller in listener.incoming() {
                let mut caller = caller.unwrap();
                let mut request = String::new();
                BufReader::new(&caller).read_line(&mut request).unwrap();
                writeln!(caller, "ok").unwrap();
            }
        });
    }

    fn core(&self) -> Core {
        self.core_with("region")
    }

    fn core_with(&self, modules: &str) -> Core {
        let config = self.root.join("config");
        let cache = self.root.join("cache");
        Core::start_with(
            &["--modules", modules],
            &[
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                ("DBUS_SYSTEM_BUS_ADDRESS", &self.bus.address),
                ("XDG_CONFIG_HOME", config.to_str().unwrap()),
                ("XDG_CACHE_HOME", cache.to_str().unwrap()),
                ("LANG", "en_US.UTF-8"),
                ("LC_TIME", "en_US.UTF-8"),
            ],
        )
    }

    fn subscribes_to_a_calendar(&self, text: &str) {
        let line = format!("{CALENDAR_LINK} Work\n");
        fs::write(self.root.join("config/mars/calendars"), line).unwrap();
        let cache = self.root.join("cache/mars/calendars");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join(CALENDAR_CACHE_NAME), text).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        timedate::lock(self.told).calls.clone()
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

struct Follower {
    client: Client,
    mirror: Mirror,
}

impl Follower {
    fn of(core: &Core) -> Follower {
        let mut client = core.client(Role::Ctl);
        client.sub(&[TOPIC, PAGE]).unwrap().unwrap();
        Follower {
            client,
            mirror: Mirror::new(),
        }
    }

    fn state_when(&mut self, topic: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            if let Some(state) = self.mirror.get(topic)
                && wanted(state)
            {
                return state.clone();
            }
            let msg = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror.apply(&msg).ok();
        }
    }
}

fn asked(core: &Core, verb: &str, args: Value) -> Result<Value, String> {
    core.client(Role::Ctl)
        .call(verb, args)
        .unwrap()
        .map_err(|error| error.code)
}

#[test]
fn the_page_shows_the_place_the_last_check_and_the_formats() {
    let machine = Machine::new("page");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    let page = follower.state_when(PAGE, |page| page["ntp"] == true);
    assert_eq!(page["city"]["name"], "Kolkata");
    assert_eq!(page["offset"], 330);
    assert_eq!(page["last_check"], CHECKED_AT);
    assert_eq!(page["formats"]["paper"], "Letter");
    assert_eq!(page["formats"]["same_as_language"], true);
    assert_eq!(page["waits_for_sign_out"], Value::Null);
    let region = follower.state_when(TOPIC, |region| region["time_zone"] == "Asia/Kolkata");
    assert_eq!(region["week_start"], "sunday");
    assert_eq!(region["month_first"], true);
    assert!(machine.calls().is_empty());
}

#[test]
fn a_city_sets_its_zone_and_is_the_one_shown() {
    let machine = Machine::new("city");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    asked(&core, "region.set", json!({"city": "DE.16 Berlin"})).unwrap();
    let page = follower.state_when(PAGE, |page| page["city"]["name"] == "Berlin");
    assert_eq!(page["city"]["country"], "Germany");
    asked(&core, "region.set", json!({"city": "IN.16 Nashik"})).unwrap();
    let first_in_india = follower.state_when(PAGE, |page| page["offset"] == 330);
    assert_eq!(first_in_india["city"]["name"], "Nashik");
    asked(&core, "region.set", json!({"city": "IN.16 Mumbai"})).unwrap();
    follower.state_when(PAGE, |page| page["city"]["name"] == "Mumbai");
    assert_eq!(
        machine.calls(),
        ["SetTimezone Europe/Berlin", "SetTimezone Asia/Kolkata"]
    );
}

#[test]
fn a_zone_changed_elsewhere_shows_up_and_leaves_the_chosen_city_behind() {
    let machine = Machine::new("elsewhere");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    asked(&core, "region.set", json!({"city": "IN.16 Nashik"})).unwrap();
    follower.state_when(PAGE, |page| page["city"]["name"] == "Nashik");
    machine
        .runtime
        .block_on(timedate::changed_elsewhere(&machine.served, "Asia/Tokyo"));
    follower.state_when(PAGE, |page| page["city"]["name"] == "Tokyo");
    follower.state_when(TOPIC, |region| region["time_zone_city"] == "Tokyo");
}

#[test]
fn the_calendar_moves_its_events_to_a_new_zone() {
    let machine = Machine::new("calendar");
    let day = Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .date()
        .checked_add(3.days())
        .unwrap();
    let date = day.strftime("%Y%m%d");
    machine.subscribes_to_a_calendar(&format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:standup\r\n\
         DTSTART:{date}T010000Z\r\nDTEND:{date}T020000Z\r\nSUMMARY:Standup\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    ));
    let core = machine.core_with("region,calendar");
    let mut follower = Follower::of(&core);
    let agenda = format!("calendar.events/{day}/{day}");
    follower.client.sub(&[agenda.as_str()]).unwrap().unwrap();
    follower.state_when(&agenda, |rows| rows[0]["sub"] == "06:30 – 07:30");
    follower.state_when(PAGE, |page| page["ntp"] == true);
    machine
        .runtime
        .block_on(timedate::changed_elsewhere(&machine.served, "Asia/Tokyo"));
    follower.state_when(&agenda, |rows| rows[0]["sub"] == "10:00 – 11:00");
}

#[test]
fn a_12_hour_clock_is_what_the_calendar_and_the_dictations_show() {
    let machine = Machine::new("hours");
    let day = Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .date()
        .checked_add(3.days())
        .unwrap();
    let date = day.strftime("%Y%m%d");
    machine.subscribes_to_a_calendar(&format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:lunch\r\n\
         DTSTART:{date}T073000Z\r\nDTEND:{date}T083000Z\r\nSUMMARY:Lunch\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    ));
    let core = machine.core_with("region,calendar,dictate");
    let dictations = core.dir.join("home/.local/share/mars-dictate");
    fs::create_dir_all(&dictations).unwrap();
    let said = json!({"t": Timestamp::now().as_second() - 60, "text": "hello", "app": ""});
    fs::write(dictations.join("history.jsonl"), format!("{said}\n")).unwrap();
    let mut follower = Follower::of(&core);
    let agenda = format!("calendar.events/{day}/{day}");
    let history = "dictate.history";
    follower
        .client
        .sub(&[agenda.as_str(), history])
        .unwrap()
        .unwrap();
    let half_of_day = |rows: &Value| {
        rows[0]["sub"]
            .as_str()
            .is_some_and(|sub| sub.contains(" AM") || sub.contains(" PM"))
    };
    follower.state_when(&agenda, |rows| rows[0]["sub"] == "13:00 – 14:00");
    follower.state_when(history, |rows| {
        rows[0]["text"] == "hello" && !half_of_day(rows)
    });

    asked(&core, "region.set", json!({"hours24": false})).unwrap();

    follower.state_when(&agenda, |rows| rows[0]["sub"] == "1:00 PM – 2:00 PM");
    follower.state_when(history, half_of_day);
}

#[test]
fn the_clock_is_turned_by_a_distance_so_a_slow_password_loses_no_time() {
    let machine = Machine::new("turned");
    let core = machine.core();
    asked(&core, "region.set", json!({"ntp": false})).unwrap();
    asked(&core, "region.set", json!({"turn_clock": -90})).unwrap();
    asked(&core, "region.set", json!({"windows_time": true})).unwrap();
    assert_eq!(
        machine.calls(),
        [
            "SetNTP false",
            "SetTime -5400000000 true",
            "SetLocalRTC true false"
        ]
    );
}

#[test]
fn a_dismissed_password_changes_nothing() {
    let machine = Machine::new("dismissed");
    timedate::lock(machine.told).dismisses = true;
    let core = machine.core();
    let mut follower = Follower::of(&core);
    let refused = asked(
        &core,
        "region.set",
        json!({"city": "DE.16 Berlin", "hours24": false}),
    );
    assert_eq!(refused.unwrap_err(), "denied");
    let page = follower.state_when(PAGE, |page| page["ntp"] == true);
    assert_eq!(page["city"]["name"], "Kolkata");
    let region = follower.state_when(TOPIC, |region| region["time_zone"] == "Asia/Kolkata");
    assert_eq!(region["hours24"], true);
    assert!(!machine.root.join("config/mars/settings.toml").exists());
}

#[test]
fn a_new_language_offers_its_keyboard_and_waits_for_a_sign_out() {
    let machine = Machine::new("language");
    machine.makes_locales();
    let conf = machine.root.join("etc/locale.conf");
    fs::write(&conf, "LANG=en_US.UTF-8\nLANGUAGE=nds_DE:de_DE\n").unwrap();
    let core = machine.core();
    let mut follower = Follower::of(&core);
    let reply = asked(&core, "region.set", json!({"language": "de_DE.UTF-8"})).unwrap();
    assert_eq!(
        reply,
        json!({"keyboard": {"language": "German", "layouts": [{"layout": "de", "variant": ""}]}})
    );
    let page = follower.state_when(PAGE, |page| page["waits_for_sign_out"] == "language");
    assert_eq!(page["language"]["name"], "Deutsch (Deutschland)");
    assert_eq!(page["formats"]["same_as_language"], true);
    let region = follower.state_when(TOPIC, |region| region["month_first"] == false);
    assert_eq!(region["week_start"], "monday");
    asked(
        &core,
        "region.set",
        json!({"language": "en_US.UTF-8", "formats": "en_IN"}),
    )
    .unwrap();
    let page = follower.state_when(PAGE, |page| page["waits_for_sign_out"] == "formats");
    assert_eq!(page["formats"]["country"], "India");
    asked(&core, "region.set", json!({"formats": ""})).unwrap();
    follower.state_when(PAGE, |page| page["waits_for_sign_out"].is_null());
    assert_eq!(fs::read_to_string(&conf).unwrap(), "LANG=en_US.UTF-8\n");
}

#[test]
fn a_language_without_its_helper_is_unavailable_and_an_unknown_one_not_found() {
    let machine = Machine::new("helperless");
    let core = machine.core();
    let refused =
        |language: &str| asked(&core, "region.set", json!({"language": language})).unwrap_err();
    assert_eq!(refused("de_DE.UTF-8"), "unavailable");
    assert_eq!(refused("xx_XX.UTF-8"), "not_found");
    assert!(machine.calls().is_empty());
}

#[test]
fn the_week_starts_where_you_say() {
    let machine = Machine::new("week");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    asked(
        &core,
        "region.set",
        json!({"week_start": "saturday", "hours24": false}),
    )
    .unwrap();
    let region = follower.state_when(TOPIC, |region| region["week_start"] == "saturday");
    assert_eq!(region["hours24"], false);
    assert!(machine.calls().is_empty());
}
