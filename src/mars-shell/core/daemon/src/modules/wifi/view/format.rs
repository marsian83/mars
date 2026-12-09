use crate::util::py::{floordiv, modulo};

const SIGNAL_FLOORS_DBM: [f64; 4] = [-60.0, -67.0, -74.0, -81.0];
const BITRATE_UNITS_PER_MBPS: f64 = 10.0;
const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86400;

pub(crate) fn bars(dbm: Option<f64>) -> usize {
    let Some(dbm) = dbm else { return 0 };
    SIGNAL_FLOORS_DBM
        .iter()
        .position(|floor| dbm >= *floor)
        .map_or(0, |weaker_floors| SIGNAL_FLOORS_DBM.len() - weaker_floors)
}

pub(crate) fn quality(dbm: Option<f64>) -> &'static str {
    ["Weak", "Weak", "Fair", "Good", "Excellent"][bars(dbm)]
}

pub(crate) fn band(mhz: i64) -> &'static str {
    if mhz < 3000 {
        "2.4 GHz"
    } else if mhz < 5925 {
        "5 GHz"
    } else {
        "6 GHz"
    }
}

pub(crate) fn rate(units: Option<i64>) -> String {
    let Some(units) = units.filter(|u| *u != 0) else {
        return "—".into();
    };
    let mbps = units as f64 / BITRATE_UNITS_PER_MBPS;
    if mbps >= 1000.0 {
        format!("{:.1} Gb/s", mbps / 1000.0)
    } else {
        format!("{mbps:.0} Mb/s")
    }
}

pub(crate) fn duration(seconds: i64) -> String {
    if seconds < MINUTE {
        format!("{seconds} s")
    } else if seconds < HOUR {
        format!("{} min", floordiv(seconds, MINUTE))
    } else if seconds < DAY {
        format!(
            "{} h {} min",
            floordiv(seconds, HOUR),
            modulo(floordiv(seconds, MINUTE), 60)
        )
    } else {
        format!(
            "{} d {} h",
            floordiv(seconds, DAY),
            modulo(floordiv(seconds, HOUR), 24)
        )
    }
}

pub(crate) fn security(kind: &str) -> String {
    match kind {
        "open" => "None",
        "psk" => "WPA Personal",
        "8021x" => "Enterprise",
        "wep" => "WEP",
        "hotspot" => "Passpoint",
        other => other,
    }
    .to_string()
}
