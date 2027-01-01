use serde_json::{Map, Value, json};

use super::{Job, Keeper, Network, Traffic, Urgency};
use crate::modules::vpn::error::VpnError;
use crate::modules::vpn::model::{Files, Iface, IfaceKind};
use crate::modules::vpn::state_file::Changes;
use crate::modules::vpn::tunnel::Started;

const SERVER: &str = "se-sto-wg-001";
const HOME: &str = "home";
const HOME_TITLE: &str = "Home Server";
const SERVER_PLACE: &str = "Sweden";
const CAFE: &str = "Cafe";
const ATTIC: &str = "Attic";
const APP_TUNNEL: &str = "nordlynx";

struct Fake {
    mono: f64,
    now: f64,
    wifi: Option<String>,
    state: Map<String, Value>,
    tunnel: Option<String>,
    app_tunnel: bool,
    received: i64,
    sent: i64,
    bypassed: bool,
    restart_fails: bool,
    lan: Option<bool>,
    done: Vec<String>,
}

impl Fake {
    fn new(state: &Value) -> Fake {
        Fake {
            mono: 1000.0,
            now: 1_800_000_000.0,
            wifi: None,
            state: state.as_object().cloned().unwrap_or_default(),
            tunnel: None,
            app_tunnel: false,
            received: 0,
            sent: 0,
            bypassed: false,
            restart_fails: false,
            lan: None,
            done: Vec::new(),
        }
    }

    fn pass(&mut self, seconds: f64) {
        self.mono += seconds;
        self.now += seconds;
    }

    fn up(&mut self, name: &str) {
        self.tunnel = Some(name.to_string());
    }

    fn effects(&mut self) -> Vec<String> {
        std::mem::take(&mut self.done)
    }
}

impl Network for Fake {
    fn mono(&self) -> f64 {
        self.mono
    }
    fn now(&self) -> f64 {
        self.now
    }
    fn files(&mut self) -> Files {
        Files {
            index: vec![
                json!({"name": SERVER, "provider": "Mullvad", "endpoints": ["198.51.100.1:51820"], "full": true}),
                json!({"name": HOME, "endpoints": ["203.0.113.9:51820"], "full": true}),
            ],
            state: self.state.clone(),
            places: Map::new(),
            killswitch: None,
            lan_in_effect: self.lan == Some(true),
            net: self
                .tunnel
                .iter()
                .map(|name| Iface {
                    name: name.clone(),
                    kind: IfaceKind::WireGuard,
                    up: true,
                    rx_packets: self.received,
                    carries_everything: true,
                })
                .chain(self.app_tunnel.then(|| Iface {
                    name: APP_TUNNEL.into(),
                    kind: IfaceKind::Tun,
                    up: true,
                    rx_packets: 1,
                    carries_everything: true,
                }))
                .collect(),
            helper: true,
            apps: Vec::new(),
        }
    }
    fn current_wifi(&mut self) -> Option<String> {
        self.wifi.clone()
    }
    fn save_state(&mut self, changes: Changes) {
        for (key, value) in changes {
            self.state.insert(key.to_string(), value);
        }
        self.state.retain(|_, v| !v.is_null());
    }
    fn connect(&mut self, name: &str, started: Started) -> Result<(), VpnError> {
        if ![SERVER, HOME].contains(&name) {
            return Err(VpnError::NoServer(name.to_string()));
        }
        let auto = started == Started::ForUntrustedNetwork;
        self.done.push(format!("connect {name} auto={auto}"));
        self.save_state(vec![
            ("profile", name.into()),
            ("auto_on", if auto { true.into() } else { Value::Null }),
            ("changed", self.now.into()),
            ("up_since", self.now.into()),
        ]);
        self.up(name);
        Ok(())
    }
    fn connect_to(&mut self, key: &str, started: Started) -> Result<(), VpnError> {
        let name = key.rsplit('/').next().unwrap_or(key).to_string();
        self.connect(&name, started)
    }
    fn disconnect(&mut self) -> Result<(), VpnError> {
        self.done.push("disconnect".into());
        self.save_state(vec![
            ("profile", Value::Null),
            ("auto_on", Value::Null),
            ("changed", self.now.into()),
        ]);
        self.tunnel = None;
        Ok(())
    }
    fn restart(&mut self, name: &str) -> Result<(), VpnError> {
        self.done.push(format!("restart {name}"));
        if self.restart_fails {
            return Err(VpnError::Refused("no".into()));
        }
        Ok(())
    }
    fn wg_error(&mut self, _name: &str, fallback: VpnError) -> VpnError {
        fallback
    }
    fn raise_killswitch(&mut self, name: &str) {
        self.done.push(format!("killswitch {name}"));
    }
    fn lower_killswitches(&mut self) {
        self.done.push("lower killswitches".into());
    }
    fn switch_lan(&mut self, on: bool) {
        self.lan = Some(on);
    }
    fn bypassed(&mut self, _name: &str) -> bool {
        self.bypassed
    }
    fn traffic(&mut self, _name: &str) -> Traffic {
        Traffic {
            received: self.received,
            sent: self.sent,
        }
    }
    fn notify(&mut self, title: &str, body: &str, _icon: &str, urgency: Urgency) {
        let critical = if urgency == Urgency::Critical {
            "!"
        } else {
            ""
        };
        self.done.push(format!("notify{critical} {title}: {body}"));
    }
    fn log(&mut self, _msg: &str) {}
}

fn started(fake: &mut Fake) -> Keeper {
    let mut keeper = Keeper::new(fake.mono, fake.wifi.clone());
    keeper.run_due(fake);
    keeper
}

fn run_soon(keeper: &mut Keeper, fake: &mut Fake, job: Job) {
    keeper.later(job, fake.mono, std::time::Duration::ZERO);
    keeper.run_due(fake);
}

#[test]
fn an_untrusted_network_turns_the_vpn_on() {
    let mut fake = Fake::new(&json!({"last": SERVER, "trusted": [ATTIC]}));
    let mut keeper = started(&mut fake);
    assert_eq!(fake.effects(), Vec::<String>::new());
    fake.wifi = Some(CAFE.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    assert_eq!(
        fake.effects(),
        [
            format!("connect {SERVER} auto=true"),
            format!("notify VPN on: {CAFE} isn't a trusted network · {SERVER_PLACE}"),
        ]
    );
    assert!(keeper.take_exit_lookup());
}

#[test]
fn an_untrusted_network_leaves_an_app_vpn_alone() {
    let mut fake = Fake::new(&json!({"last": SERVER, "trusted": [ATTIC]}));
    fake.app_tunnel = true;
    let mut keeper = started(&mut fake);
    fake.wifi = Some(CAFE.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    assert_eq!(fake.effects(), Vec::<String>::new());
}

fn first_auto_connect(state: &Value) -> String {
    let mut fake = Fake::new(state);
    let mut keeper = started(&mut fake);
    fake.wifi = Some(CAFE.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    fake.effects().remove(0)
}

#[test]
fn auto_connect_goes_to_its_own_server_not_the_last_one() {
    let chosen =
        json!({"last": SERVER, "location": "server/se-sto-wg-001", "auto_place": "server/home"});
    assert_eq!(
        first_auto_connect(&chosen),
        format!("connect {HOME} auto=true")
    );
}

#[test]
fn auto_connect_goes_to_the_most_used_place_unless_last_used_is_chosen() {
    let used = json!({"server/home": 5, "server/se-sto-wg-001": 2});
    let most_used = json!({"last": SERVER, "location": "server/se-sto-wg-001", "used": used});
    assert_eq!(
        first_auto_connect(&most_used),
        format!("connect {HOME} auto=true")
    );
    let last_used = json!({"last": SERVER, "location": "server/se-sto-wg-001", "used": used, "auto_place": "last-used"});
    assert_eq!(
        first_auto_connect(&last_used),
        format!("connect {SERVER} auto=true")
    );
}

#[test]
fn a_chosen_server_that_was_removed_falls_back_to_the_most_used() {
    let gone = json!({"auto_place": "server/gone", "used": {"server/home": 1}});
    assert_eq!(
        first_auto_connect(&gone),
        format!("connect {HOME} auto=true")
    );
}

#[test]
fn a_trusted_network_turns_an_automatic_vpn_off() {
    let mut fake = Fake::new(&json!({"last": SERVER, "trusted": [ATTIC]}));
    fake.wifi = Some(CAFE.into());
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.received = 1;
    fake.pass(60.0);
    fake.wifi = Some(ATTIC.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    assert_eq!(
        fake.effects(),
        ["disconnect", &format!("notify VPN off: {ATTIC} is trusted")]
    );
    fake.wifi = Some(CAFE.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    assert_eq!(fake.effects()[0], format!("connect {SERVER} auto=true"));
}

#[test]
fn a_vpn_turned_on_by_hand_stays_on_a_trusted_network() {
    let mut fake = Fake::new(&json!({"trusted": [ATTIC], "auto": true}));
    fake.connect(HOME, Started::ByHand).unwrap();
    fake.effects();
    let mut keeper = started(&mut fake);
    fake.wifi = Some(ATTIC.into());
    run_soon(&mut keeper, &mut fake, Job::Network);
    assert_eq!(fake.effects(), Vec::<String>::new());
}

#[test]
fn auto_off_never_connects() {
    let mut fake = Fake::new(&json!({"auto": false, "last": SERVER}));
    fake.wifi = Some(CAFE.into());
    started(&mut fake);
    assert_eq!(fake.effects(), Vec::<String>::new());
}

#[test]
fn a_dropped_tunnel_waits_while_an_app_vpn_is_up() {
    let mut fake = Fake::new(&json!({"killswitch": true}));
    fake.connect(HOME, Started::ByHand).unwrap();
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.tunnel = None;
    fake.app_tunnel = true;
    fake.pass(40.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), Vec::<String>::new());
    let wait = keeper.next_due().unwrap() - fake.mono;
    assert!(wait >= 60.0, "looks again after {wait} s");

    fake.app_tunnel = false;
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert!(fake.effects().contains(&format!("restart {HOME}")));
}

#[test]
fn an_app_vpn_coming_or_going_looks_up_the_exit_again() {
    let mut fake = Fake::new(&json!({}));
    let mut keeper = started(&mut fake);
    keeper.take_exit_lookup();
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert!(!keeper.take_exit_lookup());
    fake.app_tunnel = true;
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert!(keeper.take_exit_lookup());
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert!(!keeper.take_exit_lookup());
    fake.app_tunnel = false;
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert!(keeper.take_exit_lookup());
}

#[test]
fn a_dropped_tunnel_is_brought_back_with_growing_waits() {
    let mut fake = Fake::new(&json!({}));
    fake.connect(HOME, Started::ByHand).unwrap();
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.tunnel = None;
    fake.pass(10.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), Vec::<String>::new(), "still settling");
    fake.pass(30.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(
        fake.effects(),
        [
            format!(
                "notify! VPN disconnected: You're not protected until {HOME_TITLE} is back. Reconnecting…"
            ),
            format!("restart {HOME}"),
        ]
    );
    fake.pass(5.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), Vec::<String>::new(), "waits 10 s");
    fake.pass(6.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), [format!("restart {HOME}")]);
    fake.pass(15.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), Vec::<String>::new(), "now waits 20 s");
    fake.up(HOME);
    fake.received = 5;
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), [format!("notify VPN back: {HOME_TITLE}")]);
}

#[test]
fn a_silent_tunnel_is_restarted_once_it_had_its_chance() {
    let mut fake = Fake::new(&json!({}));
    fake.connect(HOME, Started::ByHand).unwrap();
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.pass(30.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(fake.effects(), Vec::<String>::new());
    fake.pass(20.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(
        fake.effects(),
        [
            format!("notify VPN not responding: {HOME_TITLE} isn't answering. Trying again…"),
            format!("restart {HOME}"),
        ]
    );
    fake.received = 3;
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(
        fake.effects(),
        [format!("notify VPN connected: {HOME_TITLE}")]
    );
}

#[test]
fn a_tunnel_that_stops_answering_is_restarted() {
    let mut fake = Fake::new(&json!({}));
    fake.connect(HOME, Started::ByHand).unwrap();
    fake.received = 10;
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.sent = 50;
    fake.pass(80.0);
    run_soon(&mut keeper, &mut fake, Job::Check);
    assert_eq!(
        fake.effects(),
        [
            format!("notify VPN not responding: Reconnecting to {HOME_TITLE}…"),
            format!("restart {HOME}"),
        ]
    );
}

#[test]
fn a_tunnel_brought_up_elsewhere_is_adopted() {
    let mut fake = Fake::new(&json!({}));
    fake.up(HOME);
    fake.received = 1;
    started(&mut fake);
    assert_eq!(fake.state["profile"], HOME);
    assert_eq!(fake.state["last"], HOME);
}

#[test]
fn traffic_around_the_tunnel_is_believed_the_second_time() {
    let mut fake = Fake::new(&json!({}));
    fake.connect(HOME, Started::ByHand).unwrap();
    fake.received = 1;
    let mut keeper = started(&mut fake);
    fake.effects();
    fake.bypassed = true;
    keeper.links_changed(fake.mono);
    fake.pass(1.0);
    keeper.run_due(&mut fake);
    assert_eq!(
        fake.effects(),
        Vec::<String>::new(),
        "wg-quick passes through it"
    );
    fake.pass(3.0);
    keeper.run_due(&mut fake);
    assert_eq!(
        fake.effects(),
        [
            format!(
                "notify! VPN not protecting you: Traffic was going around {HOME_TITLE}. Reconnecting…"
            ),
            format!("restart {HOME}"),
        ]
    );
    assert_eq!(fake.state["bypassed"], HOME);
    fake.bypassed = false;
    fake.pass(3.0);
    keeper.run_due(&mut fake);
    assert_eq!(fake.effects(), [format!("notify VPN back: {HOME_TITLE}")]);
    assert!(fake.state.get("bypassed").is_none());
}

#[test]
fn a_removed_server_is_forgotten() {
    let mut fake = Fake::new(&json!({"profile": "gone", "auto_on": true}));
    started(&mut fake);
    assert!(fake.state.get("profile").is_none());
    assert!(fake.state.get("auto_on").is_none());
}

#[test]
fn local_network_follows_its_setting_from_the_start() {
    let mut on_by_default = Fake::new(&json!({}));
    started(&mut on_by_default);
    assert_eq!(on_by_default.lan, Some(true));
    let mut turned_off = Fake::new(&json!({"lan": false}));
    started(&mut turned_off);
    assert_eq!(turned_off.lan, Some(false));
}
