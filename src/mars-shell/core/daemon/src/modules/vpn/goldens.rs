use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::model::{self, Group, Paths, Profile};

const GOLDENS: &str = include_str!("../../../../goldens/vpn.jsonl");

fn profile_json(p: &Profile) -> Value {
    json!({"name": p.name, "provider": p.provider, "own": p.own, "cc": p.cc,
           "country": p.country, "city": p.city, "title": p.title})
}

fn locations_json(groups: &[Group]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|g| {
                json!({
                    "provider": g.provider,
                    "countries": g.countries.iter().map(|c| json!({"key": c.key, "cc": c.cc, "name": c.name, "servers": c.servers,
                        "cities": c.cities.iter().map(|city| json!({"key": city.key, "name": city.name, "servers": city.servers})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                    "servers": g.servers.iter().map(profile_json).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

fn keys_json(ps: &[Profile], keys: &[&str]) -> BTreeMap<String, Value> {
    keys.iter()
        .map(|k| {
            (
                (*k).to_string(),
                json!([model::resolve(ps, Some(k)), model::key_title(ps, Some(k))]),
            )
        })
        .collect()
}

fn remove_tree_if_present(root: &Path) {
    if root.exists() {
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn write(root: &Path, c: &Value) {
    remove_tree_if_present(root);
    let net = root.join("sys/class/net");
    std::fs::create_dir_all(&net).unwrap();
    for (name, iface) in c["net"].as_object().unwrap() {
        let d = net.join(name).join("statistics");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            net.join(name).join("uevent"),
            iface["uevent"].as_str().unwrap(),
        )
        .unwrap();
        for (k, v) in ["rx_bytes", "tx_bytes", "rx_packets", "tx_packets"]
            .iter()
            .zip(iface["stats"].as_array().unwrap())
        {
            std::fs::write(d.join(k), format!("{v}\n")).unwrap();
        }
    }
    for (key, rel) in [
        ("index", "var/lib/mars-vpn/profiles.json"),
        ("state", "state/mars/vpn.json"),
        ("places", "state/mars/vpn-places.json"),
        ("killswitch", "run/mars-vpn/killswitch"),
    ] {
        let v = &c[key];
        if v.is_null() {
            continue;
        }
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, v.as_str().map_or_else(|| v.to_string(), String::from)).unwrap();
    }
    if c["helper"] == true {
        let h = root.join("usr/lib/mars/root/vpn-helper");
        std::fs::create_dir_all(h.parent().unwrap()).unwrap();
        std::fs::write(h, "").unwrap();
    }
}

const KEYS: [&str; 12] = [
    "Mullvad/SE",
    "Mullvad/SE/Stockholm",
    "Mullvad/US/New York NY",
    "Proton/CH",
    "Proton/GB",
    "Self-hosted/",
    "server/home",
    "server/se-sto-wg-001",
    "server/",
    "server",
    "Nowhere",
    "Mullvad/ZZ",
];
const CASES: usize = 61;

fn check_case(paths: &Paths, number: usize, c: &Value) {
    let f = model::read(paths);
    let now = c["now"].as_f64().unwrap();
    let want = &c["out"];
    let ps = f.profiles();
    let st = f.status(now);
    let case_json: String = serde_json::to_string(c)
        .unwrap()
        .chars()
        .take(600)
        .collect();
    let ctx = format!("case {number}: {case_json}");
    assert_eq!(
        json!({"kind": st.kind.as_str(), "name": st.name}),
        want["status"],
        "{ctx}"
    );
    assert_eq!(model::bar(&f, &ps, &st), want["bar"], "{ctx}");
    assert_eq!(model::cli(&ps, &st), want["cli"], "{ctx}");
    for (name, d) in want["describe"].as_object().unwrap() {
        let name = (name != "None").then_some(name.as_str());
        assert_eq!(model::describe(&ps, name), *d, "{ctx} describe {name:?}");
    }
    assert_eq!(
        Value::Array(ps.iter().map(profile_json).collect()),
        want["profiles"],
        "{ctx}"
    );
    assert_eq!(
        locations_json(&model::locations(&ps)),
        want["locations"],
        "{ctx}"
    );
    assert_eq!(json!(f.target(&ps)), want["target"], "{ctx}");
    assert_eq!(json!(keys_json(&ps, &KEYS)), want["keys"], "{ctx}");
    let exit = model::cached_exit(&f, st.tunnel_up()).filter(|e| model::exit_is_fresh(e, now));
    let mut want_panel = want["panel"].clone();
    if let Some(line) = want_panel["line"].as_str().filter(|l| l.contains("· -")) {
        let clamped = format!("{}· 0:00", line.split("· -").next().unwrap());
        want_panel["line"] = clamped.into();
    }
    assert_eq!(model::panel(&f, &ps, &st, now, exit), want_panel, "{ctx}");
}

#[test]
fn status_bar_places_and_panel_against_their_python() {
    let root = std::env::temp_dir().join(format!("mars-core-vpn-goldens-{}", std::process::id()));
    let paths = Paths::under(&root, &root.join("state/mars"));
    let mut cases = 0;
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        write(&root, &c);
        check_case(&paths, cases, &c);
        cases += 1;
    }
    remove_tree_if_present(&root);
    assert_eq!(cases, CASES);
}
