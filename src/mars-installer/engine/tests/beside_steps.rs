#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::fs;

use mars_installd::scan::PowerRefusal;
use mars_installd::scan::mains_power;
use tempfile::TempDir;

fn supply(supplies: &std::path::Path, name: &str, files: &[(&str, &str)]) {
    let dir = supplies.join(name);
    fs::create_dir_all(&dir).unwrap();
    for (file, content) in files {
        fs::write(dir.join(file), content).unwrap();
    }
}

#[test]
fn a_laptop_on_its_charger_may_shrink() {
    let supplies = TempDir::new().unwrap();
    supply(
        supplies.path(),
        "AC",
        &[("type", "Mains\n"), ("online", "1\n")],
    );
    supply(
        supplies.path(),
        "BAT0",
        &[("type", "Battery\n"), ("capacity", "55\n")],
    );
    assert_eq!(mains_power(supplies.path()), Ok(()));
}

#[test]
fn a_laptop_on_its_battery_may_not() {
    let supplies = TempDir::new().unwrap();
    supply(
        supplies.path(),
        "AC",
        &[("type", "Mains\n"), ("online", "0\n")],
    );
    supply(
        supplies.path(),
        "BAT0",
        &[("type", "Battery\n"), ("capacity", "90\n")],
    );
    assert_eq!(mains_power(supplies.path()), Err(PowerRefusal::NoCharger));
}

#[test]
fn a_nearly_empty_battery_may_not_even_on_the_charger() {
    let supplies = TempDir::new().unwrap();
    supply(
        supplies.path(),
        "AC",
        &[("type", "Mains\n"), ("online", "1\n")],
    );
    supply(
        supplies.path(),
        "BAT0",
        &[("type", "Battery\n"), ("capacity", "12\n")],
    );
    assert_eq!(
        mains_power(supplies.path()),
        Err(PowerRefusal::BatteryLow { percent: 12 })
    );
}

#[test]
fn a_mouse_battery_is_not_the_computers() {
    let supplies = TempDir::new().unwrap();
    supply(
        supplies.path(),
        "hid-mouse",
        &[
            ("type", "Battery\n"),
            ("capacity", "3\n"),
            ("scope", "Device\n"),
        ],
    );
    assert_eq!(mains_power(supplies.path()), Ok(()));
}

#[test]
fn a_desktop_without_any_battery_passes() {
    let supplies = TempDir::new().unwrap();
    supply(
        supplies.path(),
        "AC",
        &[("type", "Mains\n"), ("online", "0\n")],
    );
    assert_eq!(mains_power(supplies.path()), Ok(()));
}

#[test]
fn an_unreadable_battery_fails_closed() {
    let supplies = TempDir::new().unwrap();
    supply(supplies.path(), "BAT0", &[("type", "Battery\n")]);
    assert!(matches!(
        mains_power(supplies.path()),
        Err(PowerRefusal::Unreadable(_))
    ));
}
