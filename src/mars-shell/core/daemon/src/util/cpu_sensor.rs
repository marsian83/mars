use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::sysfs;

const HWMON: &str = "sys/class/hwmon";
const CPU_SENSORS: [&str; 5] = [
    "coretemp",
    "k10temp",
    "zenpower",
    "cpu_thermal",
    "via_cputemp",
];
const DIE_LABEL: &str = "Tdie";
const WHOLE_CPU_INPUT: &str = "temp1_input";
const MILLIDEGREES_PER_DEGREE: f64 = 1000.0;

#[must_use]
pub fn cpu_celsius(root: &Path) -> Option<f64> {
    cpu_sensors(root)?
        .iter()
        .find_map(|sensor| celsius_at(&input_of(sensor)))
}

#[must_use]
pub fn cpu_input(root: &Path) -> Option<PathBuf> {
    cpu_sensors(root)?
        .iter()
        .map(|sensor| input_of(sensor))
        .find(|input| celsius_at(input).is_some())
}

#[must_use]
pub fn celsius_at(input: &Path) -> Option<f64> {
    let millidegrees = sysfs::int(input)?;
    (millidegrees != 0).then(|| millidegrees as f64 / MILLIDEGREES_PER_DEGREE)
}

fn cpu_sensors(root: &Path) -> Option<Vec<PathBuf>> {
    let mut sensors: Vec<PathBuf> = fs::read_dir(root.join(HWMON))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|sensor| {
            sysfs::text(&sensor.join("name")).is_some_and(|name| CPU_SENSORS.contains(&&*name))
        })
        .collect();
    sensors.sort();
    Some(sensors)
}

fn input_of(sensor: &Path) -> PathBuf {
    die_input(sensor).unwrap_or_else(|| sensor.join(WHOLE_CPU_INPUT))
}

fn die_input(sensor: &Path) -> Option<PathBuf> {
    fs::read_dir(sensor).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let channel = name.strip_suffix("_label")?;
        (sysfs::text(&entry.path()).as_deref() == Some(DIE_LABEL))
            .then(|| sensor.join(format!("{channel}_input")))
    })
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    fn machine(case: &str, sensors: &[(&str, &[(&str, &str)])]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mars-cpu-sensor-{}-{case}", process::id()));
        drop(fs::remove_dir_all(&root));
        for (index, (name, files)) in sensors.iter().enumerate() {
            let sensor = root.join(HWMON).join(format!("hwmon{index}"));
            fs::create_dir_all(&sensor).unwrap();
            fs::write(sensor.join("name"), format!("{name}\n")).unwrap();
            for (file, text) in *files {
                fs::write(sensor.join(file), format!("{text}\n")).unwrap();
            }
        }
        root
    }

    fn read(case: &str, sensors: &[(&str, &[(&str, &str)])]) -> Option<f64> {
        let root = machine(case, sensors);
        let celsius = cpu_celsius(&root);
        drop(fs::remove_dir_all(&root));
        celsius
    }

    #[test]
    fn the_cpu_sensor_is_found_on_intel_amd_and_arm() {
        for name in ["coretemp", "k10temp", "zenpower", "cpu_thermal"] {
            let sensors: [(&str, &[(&str, &str)]); 3] = [
                ("nvme", &[("temp1_input", "31000")]),
                (name, &[("temp1_input", "52500")]),
                ("iwlwifi_1", &[("temp1_input", "40000")]),
            ];
            assert_eq!(read(name, &sensors), Some(52.5), "{name}");
        }
    }

    #[test]
    fn the_die_reading_wins_over_the_control_one_that_carries_an_offset() {
        let ryzen: [(&str, &[(&str, &str)]); 1] = [(
            "k10temp",
            &[
                ("temp1_input", "75000"),
                ("temp1_label", "Tctl"),
                ("temp2_input", "55000"),
                ("temp2_label", "Tdie"),
            ],
        )];
        assert_eq!(read("offset", &ryzen), Some(55.0));
    }

    #[test]
    fn a_power_meter_beside_the_sensor_is_not_read_as_one() {
        let family_15h: [(&str, &[(&str, &str)]); 2] = [
            ("fam15h_power", &[("power1_input", "9000000")]),
            ("k10temp", &[("temp1_input", "48000")]),
        ];
        assert_eq!(read("power-meter", &family_15h), Some(48.0));
    }

    #[test]
    fn the_input_found_once_reads_the_same_as_a_full_search() {
        let ryzen: [(&str, &[(&str, &str)]); 2] = [
            ("nvme", &[("temp1_input", "31000")]),
            (
                "k10temp",
                &[
                    ("temp1_input", "75000"),
                    ("temp1_label", "Tctl"),
                    ("temp2_input", "55000"),
                    ("temp2_label", "Tdie"),
                ],
            ),
        ];
        let root = machine("input", &ryzen);
        let input = cpu_input(&root);
        let celsius = input.as_deref().and_then(celsius_at);
        drop(fs::remove_dir_all(&root));
        assert_eq!(input.map(|file| file.ends_with("temp2_input")), Some(true));
        assert_eq!(celsius, Some(55.0));
    }

    #[test]
    fn a_machine_without_a_cpu_sensor_has_no_temperature() {
        let other: [(&str, &[(&str, &str)]); 2] = [
            ("nvme", &[("temp1_input", "31000")]),
            ("acpitz", &[("temp1_input", "45000")]),
        ];
        assert_eq!(read("other-sensors", &other), None);
        assert_eq!(read("no-sensors", &[]), None);
    }
}
