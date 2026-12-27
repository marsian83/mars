#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::hyprland::{Hyprland, done_or_unheard};
use common::{Bus, BusKind, Core, SHORT_WAIT, eventually, snap};
use futures_util::StreamExt;
use mars_core_proto::Role;
use serde_json::json;
use zbus::zvariant::OwnedValue;

const NAME: &str = "org.freedesktop.impl.portal.desktop.mars";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.impl.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const KEY: &str = "reduced-motion";
const QUIET: Duration = Duration::from_millis(300);

type AllSettings = HashMap<String, HashMap<String, OwnedValue>>;

fn config_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mars-core-portal-{}-{name}", std::process::id()));
    common::remove_dir_if_present(&dir);
    fs::create_dir_all(dir.join("mars/theme")).unwrap();
    fs::write(
        dir.join("mars/theme/gtk4.css"),
        "@define-color bg #2E3440;\n",
    )
    .unwrap();
    dir
}

fn no_dconf_dir(config: &Path) -> PathBuf {
    let dir = config.join("no-programs");
    fs::create_dir_all(&dir).unwrap();
    dir
}

async fn next_change(signals: &mut zbus::MessageStream) -> Option<(String, String, u32)> {
    let message = tokio::time::timeout(QUIET, signals.next())
        .await
        .ok()??
        .ok()?;
    let (namespace, key, value): (String, String, OwnedValue) =
        message.body().deserialize().ok()?;
    Some((namespace, key, u32::try_from(value).ok()?))
}

struct Served {
    _bus: Bus,
    config: PathBuf,
    core: Core,
    rt: tokio::runtime::Runtime,
    conn: zbus::Connection,
}

impl Served {
    fn start(name: &str) -> Served {
        Served::start_as(name, "")
    }

    fn start_as(name: &str, settings: &str) -> Served {
        let bus = Bus::start(BusKind::Session);
        let config = config_dir(name);
        fs::write(config.join("mars/settings.toml"), settings).unwrap();
        let hyprland = Hyprland::answering_ok(&config.join("run"));
        let core = Core::start_with(
            &["--modules", "portal,accessibility", "--allow", "portal"],
            &[
                &[
                    ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
                    ("XDG_CONFIG_HOME", config.to_str().unwrap()),
                    ("PATH", no_dconf_dir(&config).to_str().unwrap()),
                ][..],
                &hyprland.env(),
            ]
            .concat(),
        );
        eventually(SHORT_WAIT, || {
            snap(&core.socket(), "portal")["owned"] == true
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let conn = rt.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        Served {
            _bus: bus,
            config,
            core,
            rt,
            conn,
        }
    }

    fn proxy(&self) -> zbus::Proxy<'static> {
        self.rt
            .block_on(zbus::Proxy::new(&self.conn, NAME, PATH, IFACE))
            .unwrap()
    }

    fn read(&self) -> u32 {
        let proxy = self.proxy();
        self.rt.block_on(async {
            let one: OwnedValue = proxy.call("Read", &(APPEARANCE, KEY)).await.unwrap();
            let all: AllSettings = proxy.call("ReadAll", &(vec![APPEARANCE],)).await.unwrap();
            let one = u32::try_from(one).unwrap();
            assert_eq!(u32::try_from(&all[APPEARANCE][KEY]).unwrap(), one);
            one
        })
    }

    fn signals(&self) -> zbus::MessageStream {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(IFACE)
            .unwrap()
            .member("SettingChanged")
            .unwrap()
            .build();
        self.rt
            .block_on(zbus::MessageStream::for_match_rule(rule, &self.conn, None))
            .unwrap()
    }

    fn next_value(&self, signals: &mut zbus::MessageStream) -> Option<u32> {
        let (namespace, key, value) = self.rt.block_on(next_change(signals))?;
        assert_eq!((namespace.as_str(), key.as_str()), (APPEARANCE, KEY));
        Some(value)
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.config);
    }
}

#[test]
fn it_answers_reads_as_the_portal_backend_did() {
    let served = Served::start("reads");
    let proxy = served.proxy();
    served.rt.block_on(async {
        let everything: AllSettings = proxy.call("ReadAll", &(Vec::<&str>::new(),)).await.unwrap();
        assert_eq!(u32::try_from(&everything[APPEARANCE][KEY]).unwrap(), 0);
        let under: AllSettings = proxy
            .call("ReadAll", &(vec!["org.freedesktop.*"],))
            .await
            .unwrap();
        assert!(under.contains_key(APPEARANCE));
        let other: AllSettings = proxy
            .call("ReadAll", &(vec!["org.gnome.*"],))
            .await
            .unwrap();
        assert!(other.is_empty());
        let one: OwnedValue = proxy.call("Read", &(APPEARANCE, KEY)).await.unwrap();
        assert_eq!(u32::try_from(one).unwrap(), 0);
        let missing = proxy
            .call::<_, _, OwnedValue>("Read", &(APPEARANCE, "color-scheme"))
            .await
            .unwrap_err();
        let zbus::Error::MethodError(name, _, _) = missing else {
            panic!("{missing:?}");
        };
        assert_eq!(name.as_str(), "org.freedesktop.portal.Error.NotFound");
        let version: u32 = proxy.get_property("version").await.unwrap();
        assert_eq!(version, 1);
    });
}

#[test]
fn a_pulse_flips_reduced_motion_and_back_while_gtk_colours_exist() {
    let served = Served::start("pulse");
    let _in_runtime = served.rt.enter();
    let mut signals = served.signals();
    let mut client = served.core.client(Role::Ctl);
    client.call("portal.pulse", json!({})).unwrap().unwrap();
    assert_eq!(served.next_value(&mut signals), Some(1));
    assert_eq!(served.next_value(&mut signals), Some(0));
    assert_eq!(served.next_value(&mut signals), None);
    fs::remove_file(served.config.join("mars/theme/gtk4.css")).unwrap();
    client.call("portal.pulse", json!({})).unwrap().unwrap();
    assert_eq!(
        served.next_value(&mut signals),
        None,
        "no GTK colours, no pulse"
    );
}

#[test]
fn turning_reduce_motion_on_and_off_tells_apps_once_each_and_reads_answer_it() {
    let served = Served::start("switched");
    let _in_runtime = served.rt.enter();
    let mut signals = served.signals();
    let mut client = served.core.client(Role::Ctl);
    for (reduce_motion, value) in [
        (false, None),
        (true, Some(1)),
        (true, None),
        (false, Some(0)),
    ] {
        let answer = client.call("accessibility.set", json!({"reduce_motion": reduce_motion}));
        done_or_unheard(answer.unwrap());
        assert_eq!(served.next_value(&mut signals), value);
        assert_eq!(served.next_value(&mut signals), None);
        assert_eq!(served.read(), u32::from(reduce_motion));
    }
}

#[test]
fn a_pulse_while_motion_is_reduced_ends_on_reduced() {
    let served = Served::start_as("pulse-reduced", "[accessibility]\nreduce_motion = true\n");
    let _in_runtime = served.rt.enter();
    assert_eq!(served.read(), 1);
    let mut signals = served.signals();
    let mut client = served.core.client(Role::Ctl);
    client.call("portal.pulse", json!({})).unwrap().unwrap();
    assert_eq!(served.next_value(&mut signals), Some(0));
    assert_eq!(served.next_value(&mut signals), Some(1));
    assert_eq!(served.next_value(&mut signals), None);
    assert_eq!(served.read(), 1);
}

#[test]
fn a_backend_still_running_keeps_the_name_until_it_leaves() {
    let bus = Bus::start(BusKind::Session);
    let config = config_dir("queued");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let before = rt.block_on(async {
        let conn = zbus::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();
        conn.request_name(NAME).await.unwrap();
        conn
    });
    let core = Core::start_with(
        &["--modules", "portal", "--allow", "portal"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("XDG_CONFIG_HOME", config.to_str().unwrap()),
        ],
    );
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "portal")["owned"] == false
    });
    rt.block_on(before.release_name(NAME)).unwrap();
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "portal")["owned"] == true
    });
    common::remove_dir_if_present(&config);
}
