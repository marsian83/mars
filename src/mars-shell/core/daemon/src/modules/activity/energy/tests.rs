use std::env;
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use super::*;
use crate::util::package_energy::published_socket;

const SECOND: Duration = Duration::from_secs(1);
const WRAPS_AT: u64 = 262_143_328_850;

fn serve_package(socket: &Path, microjoules: Arc<AtomicU64>) {
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(socket).unwrap();
    thread::spawn(move || {
        for mut stream in listener.incoming().map_while(Result::ok) {
            let now = microjoules.load(Ordering::SeqCst);
            let reply = format!(
                "intel-rapl:0 package-0 {now} {WRAPS_AT}\nintel-rapl:0:0 core 5 {WRAPS_AT}\n"
            );
            if stream.write_all(reply.as_bytes()).is_err() {
                break;
            }
        }
    });
}

struct Machine {
    base: PathBuf,
    root: PathBuf,
    state: PathBuf,
    microjoules: Arc<AtomicU64>,
    busy_ticks: u64,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let base = env::temp_dir().join(format!("mars-energy-{name}-{}", std::process::id()));
        let root = base.join("root");
        let state = base.join("state");
        fs::create_dir_all(root.join("proc")).unwrap();
        fs::create_dir_all(&state).unwrap();
        let machine = Machine {
            base,
            root,
            state,
            microjoules: Arc::new(AtomicU64::new(1_000_000)),
            busy_ticks: 0,
        };
        machine.write_stat();
        machine
    }

    fn with_package(self, microjoules: u64) -> Machine {
        self.microjoules.store(microjoules, Ordering::SeqCst);
        serve_package(&published_socket(&self.root), Arc::clone(&self.microjoules));
        self
    }

    fn with_battery(self, status: &str, microwatts: u64) -> Machine {
        let battery = self.root.join("sys/class/power_supply/BAT0");
        fs::create_dir_all(&battery).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        fs::write(battery.join("status"), format!("{status}\n")).unwrap();
        fs::write(battery.join("power_now"), format!("{microwatts}\n")).unwrap();
        fs::write(battery.join("energy_full"), "50000000\n").unwrap();
        fs::write(battery.join("energy_now"), "35000000\n").unwrap();
        self
    }

    fn with_charge_limit(self, percent: u32) -> Machine {
        let limit = self
            .root
            .join("sys/class/power_supply/BAT0/charge_control_end_threshold");
        fs::write(limit, format!("{percent}\n")).unwrap();
        self
    }

    fn write_stat(&self) {
        let stat = format!(
            "cpu  {} 0 0 900000 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0 0 0\n",
            self.busy_ticks
        );
        fs::write(self.root.join("proc/stat"), stat).unwrap();
    }

    fn spend(&mut self, microjoules: u64, busy_seconds: u64) {
        let now = self.microjoules.load(Ordering::SeqCst);
        self.microjoules
            .store((now + microjoules) % WRAPS_AT, Ordering::SeqCst);
        self.busy_ticks += busy_seconds * rustix::param::clock_ticks_per_second();
        self.write_stat();
    }

    fn open(&self) -> Energy {
        Energy::open_under(&self.root, &self.state)
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if !thread::panicking() {
            fs::remove_dir_all(&self.base).unwrap();
        }
    }
}

fn usage(id: &str, cpu_seconds: f64) -> RowUsage<'_> {
    RowUsage {
        id,
        cpu_seconds,
        gpu_busy_seconds: 0.0,
    }
}

fn watts(summary: &Value, key: &str) -> f64 {
    summary[key]
        .as_f64()
        .unwrap_or_else(|| panic!("{key} is null in {summary}"))
}

fn second_later(energy: &mut Energy, rows: &[RowUsage<'_>]) -> EnergyTick {
    let package = read_once(&energy.root);
    energy.tick_with(package, Duration::ZERO, SECOND, rows)
}

fn run_idle_and_busy(machine: &mut Machine, energy: &mut Energy, ticks: usize) -> EnergyTick {
    let mut last = second_later(energy, &[usage("busy", 0.0), usage("quiet", 0.0)]);
    for tick in 0..ticks {
        let busy = tick % 2 == 0;
        let (microjoules, cpu) = if busy { (6_000_000, 1) } else { (2_000_000, 0) };
        machine.spend(microjoules, cpu);
        let busy_cpu = if busy { 1.0 } else { 0.0 };
        last = second_later(energy, &[usage("busy", busy_cpu), usage("quiet", 0.0)]);
    }
    last
}

#[test]
fn rows_and_idle_add_up_to_the_package() {
    let mut machine = Machine::new("sum").with_package(1_000_000);
    let mut energy = machine.open();
    let result = run_idle_and_busy(&mut machine, &mut energy, 21);
    let summary = &result.summary;
    assert_eq!(summary["measured"], true);
    assert_eq!(summary["meters"], json!(["package"]));
    let package = watts(summary, "package_w");
    assert!((package - 4.0).abs() < 0.3, "{summary}");
    assert!((watts(summary, "idle_w") - 2.0).abs() < 0.3, "{summary}");
    assert_eq!(summary["total_w"], summary["package_w"]);
    assert!(summary["rest_w"].is_null());
    let busy = &result.rows["busy"];
    let rows_and_idle = busy.watts.unwrap() + watts(summary, "idle_w");
    assert!(
        (rows_and_idle - package).abs() < 0.3,
        "{rows_and_idle} vs {package}"
    );
}

#[test]
fn a_row_with_no_cpu_or_gpu_time_is_exactly_zero() {
    let mut machine = Machine::new("zero").with_package(1_000_000);
    let mut energy = machine.open();
    let result = run_idle_and_busy(&mut machine, &mut energy, 12);
    let quiet = &result.rows["quiet"];
    assert_eq!(quiet.watts, Some(0.0));
    assert_eq!(quiet.level, "none");
    let busy_now = &result.rows["busy"];
    assert_eq!(
        busy_now.watts,
        Some(0.0),
        "the last tick of the run is an idle one"
    );
}

#[test]
fn the_counter_wrapping_still_reads_forward() {
    let mut machine = Machine::new("wrap").with_package(WRAPS_AT - 1_000_000);
    let mut energy = machine.open();
    second_later(&mut energy, &[usage("busy", 0.0)]);
    for _ in 0..3 {
        machine.spend(3_000_000, 0);
        let result = second_later(&mut energy, &[usage("busy", 0.0)]);
        assert!(
            (watts(&result.summary, "package_w") - 3.0).abs() < 0.05,
            "{}",
            result.summary
        );
    }
}

#[test]
fn a_slow_answer_lengthens_the_time_its_energy_was_spent_in() {
    let mut machine = Machine::new("slow").with_package(1_000_000);
    let mut energy = machine.open();
    second_later(&mut energy, &[usage("busy", 0.0)]);
    machine.spend(4_000_000, 1);
    let package = read_once(&energy.root);
    let result = energy.tick_with(package, SECOND, SECOND, &[usage("busy", 1.0)]);
    assert!(
        (watts(&result.summary, "package_w") - 2.0).abs() < 0.01,
        "{}",
        result.summary
    );
}

#[test]
fn without_a_meter_rows_get_levels_from_their_time_alone() {
    let machine = Machine::new("none");
    let mut energy = machine.open();
    let rows = [
        usage("compiler", 1.0),
        usage("clock", 0.02),
        usage("asleep", 0.0),
    ];
    let result = second_later(&mut energy, &rows);
    assert_eq!(result.summary["measured"], false);
    assert!(result.summary["total_w"].is_null());
    assert_eq!(result.summary["meters"], json!([]));
    assert_eq!(result.rows["compiler"].watts, None);
    assert_eq!(result.rows["compiler"].level, "high");
    assert_eq!(result.rows["clock"].level, "low");
    assert_eq!(result.rows["asleep"].level, "none");
}

#[test]
fn on_battery_the_rest_is_battery_draw_minus_the_package() {
    let mut machine = Machine::new("battery")
        .with_package(1_000_000)
        .with_battery("Discharging", 9_000_000);
    let mut energy = machine.open();
    let mut result = second_later(&mut energy, &[usage("busy", 0.0)]);
    for _ in 0..5 {
        machine.spend(4_000_000, 1);
        result = second_later(&mut energy, &[usage("busy", 1.0)]);
    }
    let summary = &result.summary;
    assert_eq!(summary["meters"], json!(["package", "battery"]));
    assert!((watts(summary, "rest_w") - 5.0).abs() < 0.01, "{summary}");
    assert!((watts(summary, "total_w") - 9.0).abs() < 0.01, "{summary}");
    let hours = 35.0 * SECONDS_PER_HOUR / 9.0 / SECONDS_PER_HOUR;
    assert!(
        (watts(summary, "hours_left") - hours).abs() < 0.01,
        "{summary}"
    );
    assert!(summary["hours_to_full"].is_null());
}

#[test]
fn energy_since_open_is_a_share_of_the_full_battery() {
    let mut machine = Machine::new("since-open")
        .with_package(1_000_000)
        .with_battery("Charging", 0);
    let mut energy = machine.open();
    let result = run_idle_and_busy(&mut machine, &mut energy, 21);
    let joules_above_idle = 10.0 * 4.0;
    let full_joules = 50.0 * SECONDS_PER_HOUR;
    let percent = result.rows["busy"].since_open_percent;
    assert!((percent - hundredths(PERCENT * joules_above_idle / full_joules)).abs() < 1e-9);
    assert!(percent > 0.0);
}

#[test]
fn a_battery_alone_measures_the_whole_machine_while_discharging() {
    let machine = Machine::new("battery-only").with_battery("Discharging", 7_000_000);
    let mut energy = machine.open();
    let result = second_later(&mut energy, &[usage("busy", 0.5)]);
    assert_eq!(result.summary["measured"], true);
    assert!((watts(&result.summary, "total_w") - 7.0).abs() < 0.01);
    assert!(result.summary["package_w"].is_null());
}

#[test]
fn charging_tells_the_time_to_the_charge_limit() {
    let machine = Machine::new("to-full")
        .with_battery("Charging", 10_000_000)
        .with_charge_limit(80);
    let mut energy = machine.open();
    let result = second_later(&mut energy, &[usage("busy", 0.0)]);
    let hours = (50.0 * 0.8 - 35.0) / 10.0;
    assert!(
        (watts(&result.summary, "hours_to_full") - hours).abs() < 0.01,
        "{}",
        result.summary
    );
    assert!(result.summary["hours_left"].is_null());
}

#[test]
fn a_charging_battery_is_no_meter() {
    let machine = Machine::new("charging").with_battery("Charging", 7_000_000);
    let mut energy = machine.open();
    let result = second_later(&mut energy, &[usage("busy", 0.5)]);
    assert_eq!(result.summary["measured"], false);
    assert_eq!(result.summary["meters"], json!(["battery"]));
}

#[test]
fn the_learned_floor_survives_closing() {
    let mut machine = Machine::new("persist").with_package(1_000_000);
    let mut energy = machine.open();
    run_idle_and_busy(&mut machine, &mut energy, 20);
    energy.close();
    let reopened = machine.open();
    let idle = reopened.models.package.idle_watts().unwrap();
    assert!((idle - 2.0).abs() < 0.01, "{idle}");
}

#[test]
fn a_busy_machine_with_no_quiet_samples_still_shares_watts_among_rows() {
    const BUSY_CORES: u64 = 8;
    const BUSY_WATTS: u64 = 22;
    const TICKS: usize = 30;
    let mut machine = Machine::new("busy-start").with_package(1_000_000);
    let mut energy = machine.open();
    let row = [usage("build", BUSY_CORES as f64)];
    second_later(&mut energy, &row);
    let mut last = second_later(&mut energy, &row);
    for _ in 0..TICKS {
        machine.spend(BUSY_WATTS * 1_000_000, BUSY_CORES);
        last = second_later(&mut energy, &row);
    }
    let summary = &last.summary;
    let package = watts(summary, "package_w");
    assert!((package - BUSY_WATTS as f64).abs() < 0.3, "{summary}");
    assert!(energy.models.package.idle_watts().is_none());
    assert!(watts(summary, "idle_w") < package / 2.0, "{summary}");
    let build = last.rows["build"].watts.unwrap();
    assert!(build > package / 2.0, "{build} of {package}");
}

#[test]
fn busy_samples_in_an_old_state_do_not_make_the_floor() {
    let mut model = Model::default();
    for _ in 0..30 {
        model.learn(&Sample {
            watts: 21.0,
            busy_cores: 8.0,
            busy_gpus: 0.0,
        });
    }
    assert!(model.idle_watts().is_none());
    for _ in 0..10 {
        model.learn(&Sample {
            watts: 5.0,
            busy_cores: 0.0,
            busy_gpus: 0.0,
        });
    }
    assert!((model.idle_watts().unwrap() - 5.0).abs() < 0.01);
}

#[test]
fn a_machine_never_quiet_learns_one_steady_floor_from_how_watts_follow_load() {
    let mut model = Model::default();
    let floor = 6.0;
    let per_core = 3.0;
    for sample in 0..600_u32 {
        let busy_cores = f64::from(1 + sample % 8);
        model.learn(&Sample {
            watts: floor + per_core * busy_cores,
            busy_cores,
            busy_gpus: 0.0,
        });
    }
    assert!(model.idle_watts().is_none());
    for (watts, busy_cores) in [(9.0, 1.0), (30.0, 8.0), (40.0, 2.0)] {
        let learned = model.floor_watts(watts, busy_cores, 0.0);
        assert!((learned - floor).abs() < 0.1, "{learned} at {watts} W");
    }
    assert!((model.rates().per_busy_core - per_core).abs() < 0.1);
}
