use std::env;
use std::process;

use super::*;

struct Machine(PathBuf);

impl Machine {
    fn new(tag: &str) -> Machine {
        let folder = env::temp_dir().join(format!("mars-battery-{tag}-{}", process::id()));
        fs::remove_dir_all(&folder).unwrap_or_default();
        fs::create_dir_all(&folder).unwrap();
        Machine(folder)
    }

    fn with(self, supply: &str, kind: &str, uevent: &[(&str, &str)]) -> Machine {
        let folder = self.0.join(supply);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("type"), format!("{kind}\n")).unwrap();
        let lines: Vec<String> = uevent
            .iter()
            .map(|(attribute, value)| {
                fs::write(folder.join(attribute), format!("{value}\n")).unwrap();
                format!("POWER_SUPPLY_{}={value}\n", attribute.to_uppercase())
            })
            .collect();
        fs::write(folder.join("uevent"), lines.concat()).unwrap();
        self
    }

    fn batteries(&self) -> Option<Batteries> {
        Batteries::read(&self.0)
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap_or_default();
    }
}

const WATT_HOUR_BATTERY: [(&str, &str); 7] = [
    ("status", "Discharging"),
    ("capacity", "60"),
    ("energy_now", "30000000"),
    ("energy_full", "50000000"),
    ("energy_full_design", "57000000"),
    ("power_now", "-8500000"),
    ("cycle_count", "212"),
];

#[test]
fn a_battery_that_counts_in_watt_hours_is_read_in_watt_hours() {
    let machine = Machine::new("energy").with("BAT0", "Battery", &WATT_HOUR_BATTERY);
    let batteries = machine.batteries().unwrap();
    let gauge = batteries.gauge();
    assert_eq!(
        (gauge.unit, gauge.now, gauge.full, gauge.rate),
        (Unit::Energy, 30_000_000, 50_000_000, 8_500_000)
    );
    assert_eq!(gauge.health_percent(), Some(88));
    assert!((batteries.watts() - 8.5).abs() < 1e-9);
    assert_eq!(batteries.most_cycles(), Some(212));
}

#[test]
fn a_battery_is_known_by_its_type_whatever_its_name() {
    let machine = Machine::new("name").with(
        "CMB0",
        "Battery",
        &[
            ("status", "Charging"),
            ("capacity", "41"),
            ("charge_now", "1640000"),
            ("charge_full", "4000000"),
            ("charge_full_design", "4000000"),
            ("current_now", "1500000"),
            ("voltage_now", "12000000"),
        ],
    );
    let batteries = machine.batteries().unwrap();
    assert_eq!((batteries.percent(), batteries.status()), (41, CHARGING));
    assert_eq!(batteries.gauge().unit, Unit::Charge);
    assert!((batteries.watts() - 18.0).abs() < 1e-9);
}

#[test]
fn a_mouse_and_a_charger_are_not_the_machines_battery() {
    let machine = Machine::new("peripheral")
        .with(
            "hidpp_battery_0",
            "Battery",
            &[
                ("scope", "Device"),
                ("capacity", "55"),
                ("status", "Discharging"),
            ],
        )
        .with("ADP1", "Mains", &[("online", "1")]);
    assert!(machine.batteries().is_none());
    assert!(system_battery_folders(&machine.0).is_empty());
}

#[test]
fn an_empty_battery_bay_is_no_battery() {
    let machine = Machine::new("absent").with(
        "BAT1",
        "Battery",
        &[("present", "0"), ("capacity", "0"), ("status", "Unknown")],
    );
    assert!(machine.batteries().is_none());
}

#[test]
fn two_batteries_add_up_in_watt_hours() {
    let machine = Machine::new("two")
        .with("BAT0", "Battery", &WATT_HOUR_BATTERY)
        .with(
            "BAT1",
            "Battery",
            &[
                ("status", "Unknown"),
                ("capacity", "100"),
                ("energy_now", "20000000"),
                ("energy_full", "20000000"),
                ("energy_full_design", "24000000"),
                ("power_now", "0"),
                ("cycle_count", "0"),
            ],
        );
    let batteries = machine.batteries().unwrap();
    let gauge = batteries.gauge();
    assert_eq!(
        (gauge.now, gauge.full, gauge.design, gauge.rate),
        (50_000_000, 70_000_000, 81_000_000, 8_500_000)
    );
    assert_eq!((batteries.percent(), batteries.status()), (71, DISCHARGING));
    assert_eq!(batteries.most_cycles(), Some(212));
    let cycles: Vec<Option<i64>> = batteries.each().iter().map(Battery::cycles).collect();
    assert_eq!(cycles, [Some(212), None]);
}

#[test]
fn batteries_counting_in_amp_hours_are_added_as_energy() {
    let amp_hour_battery = |microvolts: &'static str| {
        [
            ("status", "Discharging"),
            ("capacity", "50"),
            ("charge_now", "1000000"),
            ("charge_full", "2000000"),
            ("charge_full_design", "2000000"),
            ("current_now", "-500000"),
            ("voltage_now", "11000000"),
            ("voltage_min_design", microvolts),
        ]
    };
    let machine = Machine::new("volts")
        .with("BAT0", "Battery", &amp_hour_battery("10000000"))
        .with("BAT1", "Battery", &amp_hour_battery("20000000"));
    let gauge = machine.batteries().unwrap().gauge();
    assert_eq!(
        (gauge.unit, gauge.now, gauge.full, gauge.rate),
        (Unit::Energy, 30_000_000, 60_000_000, 15_000_000)
    );
}

#[test]
fn health_stops_at_a_hundred_and_an_uncounted_cycle_is_unknown() {
    let machine = Machine::new("wear").with(
        "BAT0",
        "Battery",
        &[
            ("capacity", "90"),
            ("energy_now", "45000000"),
            ("energy_full", "51000000"),
            ("energy_full_design", "50000000"),
            ("cycle_count", "-1"),
        ],
    );
    let batteries = machine.batteries().unwrap();
    assert_eq!(batteries.gauge().health_percent(), Some(100));
    assert_eq!(batteries.most_cycles(), None);
}

#[test]
fn a_battery_without_a_percent_gets_one_from_its_gauge() {
    let machine = Machine::new("percent").with(
        "BAT0",
        "Battery",
        &[
            ("status", "Discharging"),
            ("energy_now", "12500000"),
            ("energy_full", "50000000"),
        ],
    );
    assert_eq!(machine.batteries().unwrap().percent(), 25);
}

#[test]
fn a_watt_hour_battery_with_only_a_current_still_has_a_rate() {
    let machine = Machine::new("rate").with(
        "BAT0",
        "Battery",
        &[
            ("capacity", "50"),
            ("energy_now", "25000000"),
            ("energy_full", "50000000"),
            ("current_now", "-1000000"),
            ("voltage_now", "12000000"),
        ],
    );
    assert_eq!(machine.batteries().unwrap().gauge().rate, 12_000_000);
}
