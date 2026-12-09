use std::fs;
use std::path::Path;
use std::process;
use std::thread;

use super::descriptors::NEW_SCANS_PER_TICK;
use super::descriptors::RESCAN_CHANGED_DESCRIPTORS;
use super::descriptors::RESCAN_DESCRIPTORS;
use super::heavy::FULLY_BUSY;
use super::*;

const THREADS: u32 = 4;
const BETWEEN_READINGS: Duration = Duration::from_millis(20);
const LONG_RUNNING: Duration = Duration::from_hours(1);
const BUSY: Duration = Duration::from_millis(40);

struct Machine {
    dir: PathBuf,
    sampler: Sampler,
}

impl Machine {
    fn new(test: &str) -> Machine {
        let dir = std::env::temp_dir().join(format!("activity-sampler-{}-{test}", process::id()));
        drop(fs::remove_dir_all(&dir));
        let places = Places {
            cgroup_root: dir.clone(),
            user: dir.clone(),
            system: dir.clone(),
            proc: dir.join("proc"),
        };
        Machine {
            sampler: Sampler::new(places, THREADS),
            dir,
        }
    }

    fn cgroup(&self, name: &str, spent: Duration) -> PathBuf {
        let cgroup = self.dir.join(name);
        fs::create_dir_all(&cgroup).unwrap();
        spend(&cgroup, spent);
        cgroup
    }

    fn read(&mut self, row: &Row) -> (Usage, Duration) {
        thread::sleep(BETWEEN_READINGS);
        let sample = self
            .sampler
            .sample(std::slice::from_ref(row), &[], Levels::Keep);
        (sample.rows[0].usage, sample.elapsed)
    }

    fn busy_units(&mut self, row: &Row) -> Vec<String> {
        thread::sleep(BETWEEN_READINGS);
        let sample = self
            .sampler
            .sample(std::slice::from_ref(row), &[], Levels::Read);
        sample.rows[0]
            .children
            .iter()
            .map(|child| child.name.clone())
            .collect()
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.dir));
    }
}

fn spend(cgroup: &Path, total: Duration) {
    let cpu_stat = format!("usage_usec {}\n", total.as_micros());
    fs::write(cgroup.join("cpu.stat"), cpu_stat).unwrap();
}

fn row_counting(cgroups: &[&PathBuf]) -> Row {
    let mut row = Row::plain("app/editor".into(), RowKind::System, "Editor".into());
    row.cgroups = cgroups.iter().map(|cgroup| (*cgroup).clone()).collect();
    row
}

fn services_of(slice: &Path, counted_elsewhere: &[&PathBuf]) -> Row {
    let mut row = Row::plain("services".into(), RowKind::System, "Services".into());
    row.cgroups = vec![slice.to_path_buf()];
    row.busy_units_of = Some(slice.to_path_buf());
    row.counted_elsewhere = counted_elsewhere
        .iter()
        .map(|cgroup| (*cgroup).clone())
        .collect();
    row
}

fn close(seconds: f64, expected: Duration) -> bool {
    (seconds - expected.as_secs_f64()).abs() < 1e-9
}

#[test]
fn a_row_shows_nothing_on_its_first_reading_and_its_real_share_on_the_second() {
    let mut machine = Machine::new("first");
    let scope = machine.cgroup("scope", LONG_RUNNING);
    let row = row_counting(&[&scope]);
    let (first, _) = machine.read(&row);
    assert!(first.cpu_share.abs() < 1e-12 && first.cpu_seconds.abs() < 1e-12);
    let worked = Duration::from_millis(10);
    spend(&scope, LONG_RUNNING + worked);
    let (second, elapsed) = machine.read(&row);
    let share = worked.as_secs_f64() / (elapsed.as_secs_f64() * f64::from(THREADS));
    assert!((second.cpu_share - share).abs() < 1e-9, "{second:?}");
}

#[test]
fn a_scope_that_joins_a_row_counts_only_from_its_second_reading() {
    let mut machine = Machine::new("joins");
    let first = machine.cgroup("first", Duration::ZERO);
    machine.read(&row_counting(&[&first]));
    let second = machine.cgroup("second", LONG_RUNNING);
    let both = row_counting(&[&first, &second]);
    spend(&first, Duration::from_millis(5));
    let (joined, _) = machine.read(&both);
    assert!(
        close(joined.cpu_seconds, Duration::from_millis(5)),
        "{joined:?}"
    );
    spend(&second, LONG_RUNNING + Duration::from_millis(3));
    let (after, _) = machine.read(&both);
    assert!(
        close(after.cpu_seconds, Duration::from_millis(3)),
        "{after:?}"
    );
}

#[test]
fn a_scope_that_leaves_a_row_takes_none_of_the_others_work_with_it() {
    let mut machine = Machine::new("leaves");
    let stays = machine.cgroup("stays", Duration::ZERO);
    let leaves = machine.cgroup("leaves", LONG_RUNNING);
    machine.read(&row_counting(&[&stays, &leaves]));
    spend(&stays, Duration::from_millis(5));
    let (left, _) = machine.read(&row_counting(&[&stays]));
    assert!(
        close(left.cpu_seconds, Duration::from_millis(5)),
        "{left:?}"
    );
}

#[test]
fn work_another_row_counts_is_left_out() {
    let mut machine = Machine::new("elsewhere");
    let slice = machine.cgroup("slice", Duration::ZERO);
    let claimed = machine.cgroup("slice/claimed", Duration::ZERO);
    let mut row = row_counting(&[&slice]);
    row.counted_elsewhere = vec![claimed.clone()];
    machine.read(&row);
    spend(&slice, Duration::from_millis(8));
    spend(&claimed, Duration::from_millis(3));
    let (rest, _) = machine.read(&row);
    assert!(
        close(rest.cpu_seconds, Duration::from_millis(5)),
        "{rest:?}"
    );
}

#[test]
fn a_row_shows_nothing_the_moment_another_row_starts_counting_part_of_it() {
    let mut machine = Machine::new("claimed-later");
    let slice = machine.cgroup("slice", Duration::ZERO);
    let mut row = row_counting(&[&slice]);
    machine.read(&row);
    let claimed = machine.cgroup("slice/claimed", LONG_RUNNING);
    row.counted_elsewhere = vec![claimed.clone()];
    spend(&slice, Duration::from_millis(8));
    let (claiming, _) = machine.read(&row);
    assert!(claiming.cpu_seconds.abs() < 1e-12, "{claiming:?}");
    spend(&slice, Duration::from_millis(16));
    spend(&claimed, LONG_RUNNING + Duration::from_millis(3));
    let (rest, _) = machine.read(&row);
    assert!(
        close(rest.cpu_seconds, Duration::from_millis(5)),
        "{rest:?}"
    );
}

#[test]
fn a_busy_unit_shows_from_its_second_reading_under_its_plain_name() {
    let mut machine = Machine::new("units");
    let slice = machine.cgroup("system.slice", Duration::ZERO);
    let busy = machine.cgroup("system.slice/systemd\\x2dfsck.service", Duration::ZERO);
    machine.cgroup("system.slice/quiet.service", Duration::ZERO);
    let row = services_of(&slice, &[]);
    machine.read(&row);
    spend(&slice, BUSY);
    spend(&busy, BUSY);
    assert!(machine.busy_units(&row).is_empty());
    spend(&slice, 2 * BUSY);
    spend(&busy, 2 * BUSY);
    assert_eq!(machine.busy_units(&row), ["systemd-fsck"]);
}

#[test]
fn a_unit_another_row_counts_is_no_child_and_the_units_beside_it_still_are() {
    let mut machine = Machine::new("units-elsewhere");
    let slice = machine.cgroup("system.slice", Duration::ZERO);
    machine.cgroup("system.slice/system-getty.slice", Duration::ZERO);
    let instance = |name: &str| format!("system.slice/system-getty.slice/getty@{name}.service");
    let claimed = machine.cgroup(&instance("tty1"), Duration::ZERO);
    let beside = machine.cgroup(&instance("tty2"), Duration::ZERO);
    let row = services_of(&slice, &[&claimed]);
    machine.read(&row);
    for (reading, expected) in [(1, Vec::new()), (2, vec!["getty@tty2".to_string()])] {
        spend(&slice, 2 * reading * BUSY);
        spend(&claimed, reading * BUSY);
        spend(&beside, reading * BUSY);
        assert_eq!(machine.busy_units(&row), expected);
    }
}

#[test]
fn a_row_below_one_percent_keeps_no_marks_of_its_units() {
    let mut machine = Machine::new("units-quiet");
    let slice = machine.cgroup("system.slice", Duration::ZERO);
    let unit = machine.cgroup("system.slice/busy.service", Duration::ZERO);
    let row = services_of(&slice, &[]);
    machine.read(&row);
    spend(&slice, BUSY);
    spend(&unit, BUSY);
    machine.busy_units(&row);
    assert!(!machine.sampler.unit_marks.is_empty());
    let mut quiet = services_of(&slice, &[]);
    quiet.id = "services/quiet".into();
    machine.busy_units(&quiet);
    assert!(machine.sampler.unit_marks.is_empty());
}

#[test]
fn a_row_never_shows_more_than_every_thread_busy() {
    let mut machine = Machine::new("cap");
    let scope = machine.cgroup("scope", Duration::ZERO);
    let row = row_counting(&[&scope]);
    machine.read(&row);
    spend(&scope, LONG_RUNNING);
    let (capped, elapsed) = machine.read(&row);
    assert!((capped.cpu_share - FULLY_BUSY).abs() < 1e-9, "{capped:?}");
    assert!(close(capped.cpu_seconds, elapsed * THREADS), "{capped:?}");
}

#[test]
fn the_first_read_scans_every_new_process_and_later_ones_are_capped() {
    assert_eq!(new_scans_allowed(true), usize::MAX);
    assert_eq!(new_scans_allowed(false), NEW_SCANS_PER_TICK);
}

#[test]
fn descriptors_are_stale_a_minute_after_their_scan_or_ten_seconds_after_if_their_count_changed() {
    let scanned_at = Instant::now();
    let scanned = ScannedDescriptors {
        descriptors: Vec::new(),
        descriptor_count: 40,
        scanned: scanned_at,
    };
    let changed_long_enough = scanned_at + RESCAN_CHANGED_DESCRIPTORS;
    assert!(!scanned.is_stale(40, changed_long_enough));
    assert!(!scanned.is_stale(41, scanned_at));
    assert!(scanned.is_stale(41, changed_long_enough));
    assert!(scanned.is_stale(39, changed_long_enough));
    assert!(scanned.is_stale(40, scanned_at + RESCAN_DESCRIPTORS));
}
