use std::collections::BTreeMap;

use serde_json::Value;

use super::settings::Bluetooth;
use super::settings::Chat;
use super::settings::Device;
use super::settings::Media;
use super::settings::Network;
use super::settings::Power;
use super::settings::Sink;
use super::settings::Sound;
use super::settings::Source;
use super::settings::Sources;
use super::settings::Vpn;
use super::settings::VpnPlace;
use super::settings::Wifi;
use crate::modules::display::NightLightNow;

const WELCOME_AFTER: &str = "after";

pub(super) const TOPICS: [(&str, usize); 16] = [
    ("wifi", Source::Wifi.index()),
    ("wifi.bar", Source::Wifi.index()),
    ("wifi.networks", Source::Wifi.index()),
    ("bluetooth.paired", Source::Bluetooth.index()),
    ("audio", Source::Sound.index()),
    ("audio.sinks", Source::Sound.index()),
    ("display", Source::Display.index()),
    ("vpn", Source::Vpn.index()),
    ("vpn.places", Source::Vpn.index()),
    ("power.mode", Source::Power.index()),
    ("power.battery", Source::Power.index()),
    ("wifi.hotspot", Source::Power.index()),
    ("notify", Source::Notifications.index()),
    ("media.now", Source::Media.index()),
    ("inbox.recent", Source::Inbox.index()),
    ("welcome", Source::Welcome.index()),
];

#[derive(Default, Debug, Clone)]
pub(super) struct Topics(pub BTreeMap<String, Value>);

impl Topics {
    #[must_use]
    pub(super) fn from_hub(hub: &crate::hub::Hub) -> Topics {
        Topics(
            TOPICS
                .iter()
                .filter_map(|(t, _)| hub.get(t).map(|v| (t.to_string(), v)))
                .collect(),
        )
    }

    fn get(&self, topic: &str) -> Option<&Value> {
        self.0
            .get(topic)
            .filter(|v| !matches!(v, Value::Object(m) if m.is_empty()) && !v.is_null())
    }

    fn rows(&self, topic: &str) -> &[Value] {
        self.0
            .get(topic)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn flag_of(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

impl Sources for Topics {
    fn wifi(&self) -> Option<Wifi> {
        let w = self.get("wifi")?;
        if matches!(
            w.get("state").and_then(Value::as_str),
            None | Some("noiwd" | "nodevice" | "loading")
        ) {
            return None;
        }
        let bar = self.get("wifi.bar")?;
        let kind = text_of(bar, "kind");
        let mut networks = Vec::new();
        if let Some(c) = w.get("current").filter(|c| c.is_object()) {
            networks.push(Network {
                path: text_of(c, "id"),
                name: text_of(c, "name"),
                connected: true,
                joins: true,
            });
        }
        for n in self.rows("wifi.networks") {
            networks.push(Network {
                path: text_of(n, "id"),
                name: text_of(n, "name"),
                connected: flag_of(n, "connected"),
                joins: n.get("known").is_some_and(|k| !k.is_null()) || !flag_of(n, "lock"),
            });
        }
        Some(Wifi {
            off: kind == "off",
            connected_to: (kind == "connected").then(|| text_of(bar, "name")),
            networks,
        })
    }

    fn bluetooth(&self) -> Option<Bluetooth> {
        let p = self
            .get("bluetooth.paired")
            .filter(|p| flag_of(p, "available"))?;
        let devices = p
            .get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|d| Device {
                path: text_of(d, "id"),
                name: text_of(d, "name"),
                what: text_of(d, "kind"),
                paired: true,
                connected: flag_of(d, "connected"),
            })
            .collect();
        Some(Bluetooth {
            powered: flag_of(p, "powered"),
            devices,
        })
    }

    fn sound(&self) -> Option<Sound> {
        let a = self.get("audio");
        let sink = a.and_then(|a| a.get("sink")).filter(|v| v.is_object());
        let source = a.and_then(|a| a.get("source")).filter(|v| v.is_object());
        let rows = self.rows("audio.sinks");
        let default_sink = rows
            .iter()
            .find(|r| flag_of(r, "default"))
            .map(|r| text_of(r, "id"))
            .or_else(|| sink.map(|v| text_of(v, "name")));
        Some(Sound {
            volume: sink
                .and_then(|v| v.get("volume"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            muted: sink.is_some_and(|v| flag_of(v, "muted")),
            mic_muted: source.is_some_and(|v| flag_of(v, "muted")),
            default_sink,
            sinks: rows
                .iter()
                .map(|r| Sink {
                    id: text_of(r, "id"),
                    name: text_of(r, "name"),
                    label: text_of(r, "label"),
                    icon: text_of(r, "icon"),
                    offered: true,
                })
                .collect(),
        })
    }

    fn backlight(&self) -> Option<Option<i64>> {
        let l = self
            .get("display")?
            .get("backlight")
            .filter(|v| v.is_object())?;
        Some(l.get("percent").and_then(Value::as_i64))
    }

    fn night_light(&self) -> Option<NightLightNow> {
        NightLightNow::in_topic(self.get("display")?)
    }

    fn vpn(&self) -> Option<Vpn> {
        let v = self.get("vpn")?;
        let bar = v.get("bar").cloned().unwrap_or_default();
        let alt = text_of(&bar, "alt");
        let mut places = Vec::new();
        let mut country: BTreeMap<String, String> = BTreeMap::new();
        for r in self.rows("vpn.places") {
            let provider = text_of(r, "provider");
            match r.get("kind").and_then(Value::as_str) {
                Some("country") => {
                    let name = text_of(r, "title");
                    country.insert(text_of(r, "id"), name.clone());
                    places.push(VpnPlace {
                        key: text_of(r, "id"),
                        title: name,
                        words: format!("{provider} {}", text_of(r, "cc")),
                        provider,
                    });
                }
                Some("city") => {
                    let c = country
                        .get(&text_of(r, "parent"))
                        .cloned()
                        .unwrap_or_default();
                    places.push(VpnPlace {
                        key: text_of(r, "id"),
                        title: format!("{}, {c}", text_of(r, "title")),
                        words: format!("{provider} {c}"),
                        provider,
                    });
                }
                Some("server") => {
                    let id = text_of(r, "id");
                    let key = id.strip_prefix("server/").unwrap_or(&id).to_string();
                    places.push(VpnPlace {
                        key,
                        title: text_of(r, "title"),
                        words: provider.clone(),
                        provider,
                    });
                }
                _ => {}
            }
        }
        Some(Vpn {
            up: !matches!(alt.as_str(), "off" | ""),
            status: text_of(&bar, "tooltip")
                .split('\n')
                .next()
                .unwrap_or("")
                .to_string(),
            target: v
                .get("target")
                .and_then(Value::as_str)
                .map(|_| text_of(v, "target_title")),
            places,
        })
    }

    fn power(&self) -> Option<Power> {
        let m = self.get("power.mode")?;
        let choices = m
            .get("profiles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|p| text_of(p, "id"))
            .collect();
        Some(Power {
            current: text_of(m, "current"),
            choices,
            on_ac: self
                .get("power.battery")
                .is_some_and(|battery| flag_of(battery, "ac")),
        })
    }

    fn hotspot(&self) -> Option<bool> {
        Some(text_of(self.get("wifi.hotspot")?, "state") == "on")
    }

    fn dnd(&self) -> Option<bool> {
        self.get("notify")?.get("dnd").and_then(Value::as_bool)
    }

    fn media(&self) -> Option<Media> {
        let m = self
            .get("media.now")
            .filter(|m| m.get("player").is_some_and(|p| !p.is_null()))?;
        let song: Vec<String> = [text_of(m, "raw_title"), text_of(m, "artist")]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect();
        Some(Media {
            song: song.join(" · "),
            playing: text_of(m, "status") == "Playing",
        })
    }

    fn chats(&self) -> Vec<(String, Vec<Chat>)> {
        let mut out: Vec<(String, Vec<Chat>)> = Vec::new();
        for r in self.rows("inbox.recent") {
            let service = text_of(r, "service");
            let chat = Chat {
                id: text_of(r, "chat"),
                name: text_of(r, "name"),
                unread: r.get("unread").and_then(Value::as_i64).unwrap_or(0),
            };
            match out.iter_mut().find(|(sv, _)| *sv == service) {
                Some((_, list)) => list.push(chat),
                None => out.push((service, vec![chat])),
            }
        }
        out
    }

    fn setup_left(&self) -> Option<usize> {
        let welcome = self
            .get("welcome")
            .filter(|welcome| text_of(welcome, "stage") == WELCOME_AFTER)?;
        let left = welcome.get("left").and_then(Value::as_u64)?;
        usize::try_from(left).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use mars_core_proto::patch;
    use serde_json::Map;
    use serde_json::Value;
    use serde_json::json;

    use super::Topics;
    use crate::modules::bluetooth;
    use crate::modules::launcher::settings;
    use crate::modules::launcher::settings::Sources;
    use crate::modules::launcher::things::Thing;
    use crate::modules::wifi;
    use crate::modules::wifi::uplink::Uplink;
    use crate::util::objmgr::Objects;

    const GOLDENS: &str = include_str!("../../../../goldens/launcher.jsonl");

    fn obj(o: &mut Objects, path: &str, iface: &str, props: &Value) {
        let m: Map<String, Value> = props
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        o.entry(path.to_string())
            .or_default()
            .insert(iface.to_string(), m);
    }

    fn state(mut v: Value) -> Value {
        patch::normalize(&mut v);
        v
    }

    type Published = BTreeMap<String, Value>;

    fn wifi_topics(st: &Value, t: &mut Published) {
        let hotspot_on = st["hotspot"] == true;
        t.insert(
            "wifi.hotspot".into(),
            json!({"state": if hotspot_on { "on" } else { "off" }}),
        );
        if let Some(w) = st.get("wifi").filter(|w| !w.is_null()) {
            let mut o = Objects::new();
            let dev = "/net/connman/iwd/0/3";
            let off = w["kind"] == "off";
            obj(
                &mut o,
                dev,
                wifi::view::DEVICE,
                &json!({"Powered": !off, "Name": "wlan0", "Mode": "station"}),
            );
            let connected = w["networks"]
                .as_array()
                .unwrap()
                .iter()
                .position(|n| n["connected"] == true);
            if !off {
                let st_ = match w["kind"].as_str().unwrap() {
                    "connected" => "connected",
                    "connecting" => "connecting",
                    _ => "disconnected",
                };
                obj(
                    &mut o,
                    dev,
                    wifi::view::STATION,
                    &json!({"State": st_, "Scanning": false,
                    "ConnectedNetwork": connected.map(|i| format!("{dev}/{i}"))}),
                );
            }
            for (i, n) in w["networks"].as_array().unwrap().iter().enumerate() {
                let p = format!("{dev}/{i}");
                obj(
                    &mut o,
                    &p,
                    wifi::view::NETWORK,
                    &json!({"Name": n["name"], "Connected": n["connected"], "Device": dev,
                    "Type": n["type"], "KnownNetwork": if n["known"] == true { json!(format!("/k{i}")) } else { Value::Null }}),
                );
            }
            let r = wifi::view::read(Some(&o), &BTreeMap::new());
            let (main, rows) = wifi::view::main(&r, None, "Off", &mut wifi::view::Order::default());
            t.insert("wifi".into(), state(main));
            t.insert(
                "wifi.networks".into(),
                Value::Array(rows.into_iter().map(state).collect()),
            );
            let bar = wifi::view::bar(Some(&o), hotspot_on, &HashMap::new(), Uplink::Other);
            t.insert("wifi.bar".into(), state(bar));
        }
    }

    fn bluetooth_topics(st: &Value, t: &mut Published) {
        if let Some(b) = st.get("bluetooth").filter(|b| !b.is_null()) {
            let mut o = Objects::new();
            obj(
                &mut o,
                "/org/bluez/hci0",
                bluetooth::view::ADAPTER,
                &json!({"Powered": b["powered"]}),
            );
            for d in b["devices"].as_array().unwrap() {
                obj(
                    &mut o,
                    d["path"].as_str().unwrap(),
                    bluetooth::view::DEVICE,
                    &json!({"Alias": d["name"], "Icon": d["icon"],
                    "Paired": d["paired"], "Connected": d["connected"], "Adapter": "/org/bluez/hci0"}),
                );
            }
            t.insert(
                "bluetooth.paired".into(),
                state(bluetooth::view::paired(Some(&o))),
            );
        }
    }

    fn sound_topics(st: &Value, t: &mut Published) {
        let snd = &st["sound"];
        t.insert("audio".into(), state(json!({"ready": true, "sink": {"volume": snd["volume"], "muted": snd["muted"], "name": snd["default_sink"]},
            "source": {"muted": snd["mic_muted"]}})));
        let sinks: Vec<Value> = snd["sinks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["offered"] == true || e["id"] == snd["default_sink"])
            .map(|e| json!({"id": e["id"], "name": e["name"], "label": e["label"], "icon": e["icon"], "default": e["id"] == snd["default_sink"]}))
            .collect();
        t.insert("audio.sinks".into(), Value::Array(sinks));
    }

    fn vpn_topics(st: &Value, t: &mut Published) {
        let backlight = st["backlight"]
            .as_i64()
            .map(|p| json!({"device": "intel_backlight", "percent": p}));
        t.insert(
            "display".into(),
            state(json!({"backlight": backlight, "nightlight": {"on": st["night_light"]}})),
        );
        if let Some(v) = st.get("vpn") {
            let mut places = Vec::new();
            for g in v["groups"].as_array().unwrap() {
                for c in g["countries"].as_array().unwrap() {
                    places.push(json!({"id": c["key"], "kind": "country", "provider": g["provider"], "title": c["name"], "cc": c["cc"]}));
                    for city in c["cities"].as_array().unwrap() {
                        places.push(json!({"id": city["key"], "kind": "city", "parent": c["key"], "provider": g["provider"], "title": city["name"]}));
                    }
                }
                for sv in g["servers"].as_array().unwrap() {
                    places.push(json!({"id": format!("server/{}", sv["name"].as_str().unwrap()), "kind": "server", "provider": g["provider"], "title": sv["title"]}));
                }
            }
            t.insert("vpn.places".into(), Value::Array(places));
            t.insert("vpn".into(), state(json!({"ready": true, "bar": v["state"], "target": v["target"], "target_title": v["target_title"]})));
        }
    }

    fn topics_of(st: &Value) -> Topics {
        let mut t = Published::new();
        wifi_topics(st, &mut t);
        bluetooth_topics(st, &mut t);
        sound_topics(st, &mut t);
        vpn_topics(st, &mut t);
        let p = &st["power"];
        let profiles: Vec<Value> = p["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| json!({"id": c}))
            .collect();
        t.insert(
            "power.mode".into(),
            json!({"current": p["current"], "profiles": profiles}),
        );
        t.insert(
            "power.battery".into(),
            json!({"present": true, "ac": p["on_ac"]}),
        );
        t.insert(
            "notify".into(),
            json!({"dnd": st["dnd"], "server": "owned"}),
        );
        t.insert("media.now".into(), match st.get("media").filter(|m| !m.is_null()) {
            Some(m) => json!({"player": "p", "status": if m["playing"] == true { "Playing" } else { "Paused" }, "raw_title": m["title"], "artist": m["artist"]}),
            None => json!({"title": "", "subtitle": "", "bar_label": ""}),
        });
        let mut recent = Vec::new();
        for sc in st["chats"].as_array().unwrap() {
            for c in sc[1].as_array().unwrap() {
                recent.push(json!({"id": format!("{}/{}", sc[0].as_str().unwrap(), c["id"].as_str().unwrap()), "service": sc[0], "chat": c["id"],
                    "name": c["name"], "unread": c["unread"]}));
            }
        }
        t.insert("inbox.recent".into(), Value::Array(recent));
        Topics(t)
    }

    fn view(t: &Thing) -> Value {
        json!([
            t.title,
            t.kind,
            t.sub,
            t.glyph,
            t.key,
            t.verbs,
            t.stated,
            t.weight,
            t.level,
            t.takes_level,
            t.confirm,
            t.act.wire(),
            t.level_act.map(|l| l.to_percent(40).wire())
        ])
    }

    #[test]
    fn things_from_the_topics_are_the_fixtures_things() {
        let states = GOLDENS
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .find(|c| c["fn"] == "states")
            .unwrap();
        let mut n = 0;
        for (name, st) in states["in"].as_object().unwrap() {
            let topics = topics_of(st);
            let fixture = crate::modules::launcher::goldens::fixture(st.clone());
            for i in 0..settings::SOURCES {
                let mut got: Vec<Value> = settings::source(i, &topics).iter().map(view).collect();
                let mut want: Vec<Value> = settings::source(i, fixture.as_ref())
                    .iter()
                    .map(view)
                    .collect();
                if i == 0 {
                    got.sort_by_key(|v| v[4].as_str().unwrap().to_string());
                    want.sort_by_key(|v| v[4].as_str().unwrap().to_string());
                }
                assert_eq!(got, want, "{name}, source {i}");
                n += got.len();
            }
        }
        assert!(n > 100, "{n}");
        let none = Topics::default();
        assert!(
            none.wifi().is_none()
                && none.bluetooth().is_none()
                && none.vpn().is_none()
                && none.media().is_none()
        );
        assert!(none.sound().is_some());
    }
}
