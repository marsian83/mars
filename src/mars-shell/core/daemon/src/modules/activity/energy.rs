mod battery;
mod machine_cpu;
mod model;
mod window;

#[cfg(test)]
mod accuracy;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;
use serde_json::json;

use battery::Battery;
use battery::BatteryReading;
use machine_cpu::MachineCpu;
use model::Model;
use model::Models;
use model::Rates;
use model::Sample;
use window::FitCheck;
use window::Meters;
use window::TickEnergy;
use window::Window;

use crate::util::package_energy::PackageReading;
use crate::util::package_energy::read_once;
use crate::util::system_root;

const STATE_FILE: &str = "energy-model.json";
const LOW_BELOW_WATTS: f64 = 0.5;
const HIGH_FROM_WATTS: f64 = 2.0;
const USAGE_MARKS_KEPT: usize = 8;
const PACKAGE_WATTS_STALE_AFTER_TICKS: u64 = 3;
const SECONDS_PER_HOUR: f64 = 3600.0;
const PERCENT: f64 = 100.0;

pub(super) struct RowUsage<'row> {
    pub(super) id: &'row str,
    pub(super) cpu_seconds: f64,
    pub(super) gpu_busy_seconds: f64,
}

pub(super) struct RowEnergy {
    pub(super) watts: Option<f64>,
    pub(super) level: &'static str,
    pub(super) since_open_percent: f64,
}

pub(super) struct EnergyTick {
    pub(super) summary: Value,
    pub(super) rows: HashMap<String, RowEnergy>,
}

struct UsageMark {
    tick: u64,
    seconds_since_open: f64,
    cpu_busy_seconds: Option<f64>,
    gpu_busy_seconds: f64,
}

struct TickReading {
    tick: u64,
    package: PackageReading,
}

#[derive(Clone, Copy)]
struct PackageWatts {
    watts: f64,
    tick: u64,
}

#[derive(Clone, Copy)]
struct MeasuredWatts {
    base: f64,
    package: Option<f64>,
    battery: Option<f64>,
}

pub(super) struct Energy {
    state_file: PathBuf,
    models: Models,
    root: PathBuf,
    battery: Option<Battery>,
    battery_full_joules: Option<f64>,
    machine_cpu: MachineCpu,
    tick: u64,
    seconds_since_open: f64,
    gpu_busy_seconds: f64,
    marks: VecDeque<UsageMark>,
    last_package_reading: Option<TickReading>,
    package_watts: Option<PackageWatts>,
    fit_check: Option<FitCheck>,
    window: Window,
    since_open_joules: HashMap<String, f64>,
}

impl Energy {
    pub(super) fn open(state_dir: &Path) -> Energy {
        Energy::open_under(&system_root(), state_dir)
    }

    pub(super) fn open_under(root: &Path, state_dir: &Path) -> Energy {
        let state_file = state_dir.join(STATE_FILE);
        let battery = Battery::find(root);
        Energy {
            models: load_models(&state_file),
            state_file,
            root: root.to_owned(),
            battery_full_joules: battery.as_ref().and_then(Battery::full_joules),
            battery,
            machine_cpu: MachineCpu::new(root),
            tick: 0,
            seconds_since_open: 0.0,
            gpu_busy_seconds: 0.0,
            marks: VecDeque::new(),
            last_package_reading: None,
            package_watts: None,
            fit_check: None,
            window: Window::default(),
            since_open_joules: HashMap::new(),
        }
    }

    pub(super) fn tick(&mut self, elapsed: Duration, rows: &[RowUsage<'_>]) -> EnergyTick {
        let asked = Instant::now();
        let package = read_once(&self.root);
        self.tick_with(package, asked.elapsed(), elapsed, rows)
    }

    fn tick_with(
        &mut self,
        package: Option<PackageReading>,
        waited: Duration,
        elapsed: Duration,
        rows: &[RowUsage<'_>],
    ) -> EnergyTick {
        self.tick += 1;
        self.seconds_since_open += elapsed.as_secs_f64();
        self.mark_usage(rows, waited);
        self.take_package_reading(package);
        let battery = self.battery.as_ref().map(Battery::read);
        let measured = self.measure(battery.as_ref());
        let seconds = elapsed.as_secs_f64();
        let (idle_joules, row_joules) = self.split(measured, seconds, rows);
        if measured.is_some() {
            for (id, joules) in &row_joules {
                *self.since_open_joules.entry(id.clone()).or_default() += joules;
            }
        }
        self.window.push(TickEnergy {
            seconds,
            meters: Meters {
                package: measured.is_some_and(|m| m.package.is_some()),
                battery: measured.is_some_and(|m| m.battery.is_some()),
            },
            package_joules: measured
                .and_then(|m| m.package)
                .map(|watts| watts * seconds),
            battery_joules: measured
                .and_then(|m| m.battery)
                .map(|watts| watts * seconds),
            charge_joules: battery
                .as_ref()
                .and_then(|reading| reading.charge_watts)
                .map(|watts| watts * seconds),
            idle_joules,
            fit_check: self.fit_check.take(),
            row_joules,
        });
        EnergyTick {
            summary: self.summary(measured.is_some(), battery.as_ref()),
            rows: rows
                .iter()
                .map(|row| (row.id.to_owned(), self.row_energy(row)))
                .collect(),
        }
    }

    pub(super) fn close(&mut self) {
        save_models(&self.state_file, &self.models);
        self.marks.clear();
        self.last_package_reading = None;
        self.package_watts = None;
        self.window.clear();
        self.since_open_joules.clear();
    }

    fn mark_usage(&mut self, rows: &[RowUsage<'_>], waited: Duration) {
        self.gpu_busy_seconds += rows.iter().map(|row| row.gpu_busy_seconds).sum::<f64>();
        if self.marks.len() == USAGE_MARKS_KEPT {
            self.marks.pop_front();
        }
        self.marks.push_back(UsageMark {
            tick: self.tick,
            seconds_since_open: self.seconds_since_open + waited.as_secs_f64(),
            cpu_busy_seconds: self.machine_cpu.busy_seconds(),
            gpu_busy_seconds: self.gpu_busy_seconds,
        });
    }

    fn usage_between(&self, from_tick: u64, to_tick: u64) -> Option<Usage> {
        let mark = |tick| self.marks.iter().find(|mark| mark.tick == tick);
        let (from, to) = (mark(from_tick)?, mark(to_tick)?);
        let seconds = to.seconds_since_open - from.seconds_since_open;
        (seconds > 0.0).then_some(Usage {
            seconds,
            busy_cores: (to.cpu_busy_seconds? - from.cpu_busy_seconds?) / seconds,
            busy_gpus: (to.gpu_busy_seconds - from.gpu_busy_seconds) / seconds,
        })
    }

    fn take_package_reading(&mut self, package: Option<PackageReading>) {
        let Some(package) = package else {
            self.last_package_reading = None;
            return;
        };
        let reading = TickReading {
            tick: self.tick,
            package,
        };
        if let Some(earlier) = self.last_package_reading.take()
            && let Some(usage) = self.usage_between(earlier.tick, reading.tick)
        {
            let watts = reading
                .package
                .counters
                .joules_since(&earlier.package.counters)
                / usage.seconds;
            self.package_watts = Some(PackageWatts {
                watts,
                tick: reading.tick,
            });
            self.fit_check = learn(&mut self.models.package, watts, &usage);
        }
        self.last_package_reading = Some(reading);
    }

    fn measure(&mut self, battery: Option<&BatteryReading>) -> Option<MeasuredWatts> {
        let package_watts = self
            .package_watts
            .filter(|package| self.tick - package.tick <= PACKAGE_WATTS_STALE_AFTER_TICKS)
            .map(|package| package.watts);
        let battery_watts = battery.and_then(|reading| reading.discharge_watts);
        if package_watts.is_none()
            && let Some(watts) = battery_watts
            && let Some(usage) = self.usage_between(self.tick - 1, self.tick)
        {
            self.fit_check = learn(&mut self.models.battery, watts, &usage);
        }
        let base_watts = package_watts.or(battery_watts)?;
        Some(MeasuredWatts {
            base: base_watts,
            package: package_watts,
            battery: battery_watts,
        })
    }

    fn model_for(&self, measured: Option<MeasuredWatts>) -> &Model {
        match measured {
            Some(MeasuredWatts { package: None, .. }) => &self.models.battery,
            _ => &self.models.package,
        }
    }

    fn split(
        &self,
        measured: Option<MeasuredWatts>,
        seconds: f64,
        rows: &[RowUsage<'_>],
    ) -> (Option<f64>, HashMap<String, f64>) {
        let model = self.model_for(measured);
        let predicted = predicted_joules(model.rates(), rows);
        let Some(measured) = measured else {
            return (None, predicted);
        };
        let machine = self
            .usage_between(self.tick - 1, self.tick)
            .map_or((0.0, 0.0), |usage| (usage.busy_cores, usage.busy_gpus));
        let idle_watts = model
            .floor_watts(measured.base, machine.0, machine.1)
            .min(measured.base);
        let predicted_total: f64 = predicted.values().sum();
        if predicted_total <= 0.0 {
            let rows = predicted.into_keys().map(|id| (id, 0.0)).collect();
            return (Some(measured.base * seconds), rows);
        }
        let active_joules = (measured.base - idle_watts) * seconds;
        let rows = predicted
            .into_iter()
            .map(|(id, joules)| (id, active_joules * joules / predicted_total))
            .collect();
        (Some(idle_watts * seconds), rows)
    }

    fn summary(&self, measured: bool, battery: Option<&BatteryReading>) -> Value {
        let package_w = self.window.average_watts(|tick| tick.package_joules);
        let battery_w = self.window.average_watts(|tick| tick.battery_joules);
        let rest_w = package_w
            .zip(battery_w)
            .map(|(package, battery)| (battery - package).max(0.0));
        let total_w = package_w
            .map(|package| package + rest_w.unwrap_or(0.0))
            .or(battery_w);
        let hours_left = battery
            .and_then(|reading| reading.remaining_joules)
            .zip(battery_w.filter(|watts| *watts > 0.0))
            .map(|(joules, watts)| joules / watts / SECONDS_PER_HOUR);
        let charge_w = self.window.average_watts(|tick| tick.charge_joules);
        let hours_to_full = battery
            .and_then(|reading| reading.joules_to_full)
            .zip(charge_w.filter(|watts| *watts > 0.0))
            .map(|(joules, watts)| joules / watts / SECONDS_PER_HOUR);
        json!({
            "measured": measured,
            "total_w": total_w.map(hundredths),
            "package_w": package_w.map(hundredths),
            "rest_w": rest_w.map(hundredths),
            "idle_w": self.window.average_watts(|tick| tick.idle_joules).map(hundredths),
            "hours_left": hours_left.map(hundredths),
            "hours_to_full": hours_to_full.map(hundredths),
            "meters": self.meters(),
            "fit_error_w": self.window.fit_error_watts().map(hundredths),
        })
    }

    fn meters(&self) -> Vec<&'static str> {
        let package = self.last_package_reading.is_some().then_some("package");
        let battery = self.battery.as_ref().map(|_| "battery");
        package.into_iter().chain(battery).collect()
    }

    fn row_energy(&self, row: &RowUsage<'_>) -> RowEnergy {
        let measured = self.window.average_watts(|tick| tick.idle_joules).is_some();
        let idle_row = row.cpu_seconds <= 0.0 && row.gpu_busy_seconds <= 0.0;
        let watts = if idle_row {
            0.0
        } else {
            self.window.row_watts(row.id)
        };
        let since_open_joules = self.since_open_joules.get(row.id).copied().unwrap_or(0.0);
        RowEnergy {
            watts: measured.then_some(hundredths(watts)),
            level: level(watts),
            since_open_percent: self
                .battery_full_joules
                .map_or(0.0, |full| hundredths(PERCENT * since_open_joules / full)),
        }
    }
}

struct Usage {
    seconds: f64,
    busy_cores: f64,
    busy_gpus: f64,
}

fn learn(model: &mut Model, watts: f64, usage: &Usage) -> Option<FitCheck> {
    let predicted_watts = model.idle_watts().map(|idle| {
        idle + model
            .rates()
            .active_watts(usage.busy_cores, usage.busy_gpus)
    });
    model.learn(&Sample {
        watts,
        busy_cores: usage.busy_cores,
        busy_gpus: usage.busy_gpus,
    });
    predicted_watts.map(|predicted_watts| FitCheck {
        predicted_watts,
        measured_watts: watts,
    })
}

fn predicted_joules(rates: Rates, rows: &[RowUsage<'_>]) -> HashMap<String, f64> {
    rows.iter()
        .map(|row| {
            (
                row.id.to_owned(),
                rates.active_watts(row.cpu_seconds, row.gpu_busy_seconds),
            )
        })
        .collect()
}

fn level(watts: f64) -> &'static str {
    if watts <= 0.0 {
        "none"
    } else if watts < LOW_BELOW_WATTS {
        "low"
    } else if watts < HIGH_FROM_WATTS {
        "medium"
    } else {
        "high"
    }
}

fn hundredths(value: f64) -> f64 {
    (value * PERCENT).round() / PERCENT
}

fn load_models(state_file: &Path) -> Models {
    match fs::read_to_string(state_file) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
            log::warn!(
                "{}: {error}; learning the energy model again",
                state_file.display()
            );
            Models::default()
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Models::default(),
        Err(error) => {
            log::warn!("reading {}: {error}", state_file.display());
            Models::default()
        }
    }
}

fn save_models(state_file: &Path, models: &Models) {
    let text = serde_json::to_string(models).expect("the energy model is plain numbers");
    let written = state_file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(state_file, text));
    if let Err(error) = written {
        log::warn!("saving {}: {error}", state_file.display());
    }
}
