#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

use std::env;
use std::fs::{self, File, FileTimes, Permissions};
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::time::{Duration, SystemTime};

const MINUTE: Duration = Duration::from_mins(1);
const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);
const CONTENTS: &[u8] = b"cached";
const PAGE_BYTES: usize = 900_000;
const NO_ACCESS: u32 = 0o000;
const OWNER_ONLY: u32 = 0o700;
const MODEL: &str = "model.onnx";
const UNUSED_SINCE: &str = "model.unused-since";
const MODEL_LOCK: &str = "model.lock";

struct Home {
    root: PathBuf,
}

impl Home {
    fn new(test: &str) -> Home {
        let root = env::temp_dir().join(format!("mars-cleanup-{}-{test}", process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("config/mars")).unwrap();
        fs::create_dir_all(root.join("prefix/share/mars")).unwrap();
        fs::create_dir_all(root.join("cache")).unwrap();
        Home { root }
    }

    fn with_jobs(test: &str, jobs: &[String]) -> Home {
        let home = Home::new(test);
        home.jobs(jobs);
        home
    }

    fn jobs(&self, jobs: &[String]) {
        fs::write(
            self.root.join("prefix/share/mars/cleanup.toml"),
            jobs.concat(),
        )
        .unwrap();
    }

    fn settings(&self, text: &str) {
        fs::write(self.root.join("config/mars/settings.toml"), text).unwrap();
    }

    fn cached(&self, relative: &str) -> PathBuf {
        self.root.join("cache").join(relative)
    }

    fn stated(&self, relative: &str) -> PathBuf {
        self.root.join("state").join(relative)
    }

    fn state_file(&self, relative: &str, unused_for: Duration) -> PathBuf {
        let last_used = SystemTime::now() - unused_for;
        write_file(&self.stated(relative), CONTENTS, last_used, last_used)
    }

    fn outside(&self, relative: &str) -> PathBuf {
        self.root.join("outside").join(relative)
    }

    fn file(&self, relative: &str, unused_for: Duration) -> PathBuf {
        let last_used = SystemTime::now() - unused_for;
        write_file(&self.cached(relative), CONTENTS, last_used, last_used)
    }

    fn cleanup(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mars-cleanup"))
            .args(args)
            .env("MARS_PREFIX", self.root.join("prefix"))
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_CACHE_HOME", self.root.join("cache"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .output()
            .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn job(name: &str, folder: &str, limits: &str) -> String {
    format!("[[job]]\nname = \"{name}\"\nfolder = \"{folder}\"\n{limits}\n\n")
}

fn unused_model(name: &str, folder: &str) -> String {
    unused_file(name, folder, MODEL, UNUSED_SINCE, "")
}

fn unused_file(name: &str, folder: &str, file: &str, marker: &str, more: &str) -> String {
    format!(
        "[[unused_file]]\nname = \"{name}\"\nfolder = \"{folder}\"\nfile = \"{file}\"\n\
         marker = \"{marker}\"\nmax_age_days = 1\n{more}\n"
    )
}

fn locked_model(name: &str, folder: &str) -> String {
    unused_file(
        name,
        folder,
        MODEL,
        UNUSED_SINCE,
        &format!("lock = \"{MODEL_LOCK}\"\n"),
    )
}

fn write_file(path: &Path, contents: &[u8], accessed: SystemTime, modified: SystemTime) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = File::create(path).unwrap();
    file.write_all(contents).unwrap();
    let times = FileTimes::new()
        .set_accessed(accessed)
        .set_modified(modified);
    file.set_times(times).unwrap();
    path.to_path_buf()
}

fn backdate(folder: &Path, by: Duration) {
    let time = SystemTime::now() - by;
    let times = FileTimes::new().set_accessed(time).set_modified(time);
    File::open(folder).unwrap().set_times(times).unwrap();
}

fn noise(length: usize) -> Vec<u8> {
    let mut state: u32 = 0x2545_f491;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

fn stdout_of_success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn stderr_of_failure(output: Output) -> String {
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn files_unused_for_longer_than_the_age_limit_are_removed() {
    let home = Home::with_jobs("age", &[job("previews", "previews", "max_age_days = 7")]);
    let old = home.file("previews/old", DAY * 8);
    let recent = home.file("previews/recent", DAY * 6);
    let stdout = stdout_of_success(home.cleanup(&[]));
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(stdout.starts_with("previews: removed 1 file, "), "{stdout}");
}

#[test]
fn the_size_limit_removes_the_least_recently_used_first() {
    let home = Home::with_jobs("size", &[job("pages", "pages", "max_megabytes = 2")]);
    let page = noise(PAGE_BYTES);
    let now = SystemTime::now();
    let read_lately = home.cached("pages/read-lately");
    let oldest = home.cached("pages/oldest");
    let newer = home.cached("pages/newer");
    write_file(&read_lately, &page, now - HOUR * 2, now - DAY * 10);
    write_file(&oldest, &page, now - DAY * 5, now - DAY * 5);
    write_file(&newer, &page, now - DAY * 3, now - DAY * 3);
    stdout_of_success(home.cleanup(&[]));
    assert!(!oldest.exists());
    assert!(read_lately.exists());
    assert!(newer.exists());
}

#[test]
fn the_count_limit_keeps_the_most_recently_used() {
    let home = Home::with_jobs("count", &[job("clips", "clips", "max_files = 2")]);
    let oldest = home.file("clips/a", DAY * 4);
    let older = home.file("clips/b", DAY * 3);
    let newer = home.file("clips/c", DAY * 2);
    let newest = home.file("clips/d", DAY);
    stdout_of_success(home.cleanup(&[]));
    assert!(!oldest.exists());
    assert!(!older.exists());
    assert!(newer.exists());
    assert!(newest.exists());
}

#[test]
fn files_used_within_the_last_hour_stay_even_over_the_limit() {
    let home = Home::with_jobs("grace", &[job("clips", "clips", "max_files = 1")]);
    let old = home.file("clips/old", DAY * 2);
    let fresh = home.file("clips/fresh", MINUTE * 10);
    let fresher = home.file("clips/fresher", MINUTE * 5);
    let stdout = stdout_of_success(home.cleanup(&[]));
    assert!(!old.exists());
    assert!(fresh.exists());
    assert!(fresher.exists());
    assert!(stdout.contains("in 2 files left"), "{stdout}");
}

#[test]
fn a_file_dated_in_the_future_counts_as_just_used() {
    let home = Home::with_jobs("future", &[job("clips", "clips", "max_files = 1")]);
    let tomorrow = SystemTime::now() + DAY;
    let day_after = tomorrow + DAY;
    let soon = write_file(&home.cached("clips/soon"), CONTENTS, tomorrow, tomorrow);
    let later = write_file(&home.cached("clips/later"), CONTENTS, day_after, day_after);
    stdout_of_success(home.cleanup(&[]));
    assert!(soon.exists());
    assert!(later.exists());
}

#[test]
fn symlinks_are_neither_removed_nor_followed() {
    let home = Home::with_jobs("symlinks", &[job("links", "links", "max_age_days = 1")]);
    let long_ago = SystemTime::now() - DAY * 30;
    let target = write_file(&home.outside("target"), CONTENTS, long_ago, long_ago);
    let behind_link = write_file(&home.outside("folder/kept"), CONTENTS, long_ago, long_ago);
    let stale = home.file("links/stale", DAY * 3);
    let file_link = home.cached("links/file-link");
    let folder_link = home.cached("links/folder-link");
    symlink(&target, &file_link).unwrap();
    symlink(home.outside("folder"), &folder_link).unwrap();
    stdout_of_success(home.cleanup(&[]));
    assert!(!stale.exists());
    assert!(target.exists());
    assert!(behind_link.exists());
    assert!(fs::symlink_metadata(&file_link).is_ok());
    assert!(fs::symlink_metadata(&folder_link).is_ok());
}

#[test]
fn a_folder_outside_the_cache_is_rejected_and_the_other_jobs_still_run() {
    let home = Home::new("outside");
    let long_ago = SystemTime::now() - DAY * 30;
    let outside = write_file(&home.outside("precious"), CONTENTS, long_ago, long_ago);
    let absolute = home.outside("").display().to_string();
    home.jobs(&[
        job("climbs", "../outside", "max_age_days = 1"),
        job("absolute", &absolute, "max_age_days = 1"),
        job("inside", "inside", "max_age_days = 1"),
    ]);
    let stale = home.file("inside/stale", DAY * 3);
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(errors.contains("job climbs"), "{errors}");
    assert!(errors.contains("job absolute"), "{errors}");
    assert!(outside.exists());
    assert!(!stale.exists());
}

#[test]
fn a_settings_override_replaces_only_the_limits_it_names() {
    let home = Home::with_jobs(
        "override",
        &[job("clips", "clips", "max_files = 1\nmax_age_days = 10")],
    );
    home.settings("[cleanup.clips]\nmax_files = 3\n");
    let ancient = home.file("clips/ancient", DAY * 20);
    let older = home.file("clips/older", DAY * 2);
    let newer = home.file("clips/newer", DAY);
    stdout_of_success(home.cleanup(&[]));
    assert!(!ancient.exists());
    assert!(older.exists());
    assert!(newer.exists());
}

#[test]
fn only_folders_the_run_emptied_are_removed_and_never_the_job_folder() {
    let home = Home::with_jobs(
        "folders",
        &[
            job("nested", "nested", "max_age_days = 1"),
            job("bare", "bare", "max_age_days = 1"),
        ],
    );
    home.file("nested/emptied/deeper/old", DAY * 3);
    let young = home.file("nested/kept/young", HOUR * 2);
    home.file("bare/emptied/old", DAY * 3);
    let already_empty = home.cached("bare/already-empty");
    fs::create_dir(&already_empty).unwrap();
    for folder in [
        "nested/emptied/deeper",
        "nested/emptied",
        "bare/emptied",
        "bare/already-empty",
    ] {
        backdate(&home.cached(folder), DAY * 3);
    }
    stdout_of_success(home.cleanup(&[]));
    assert!(!home.cached("nested/emptied").exists());
    assert!(young.exists());
    assert!(!home.cached("bare/emptied").exists());
    assert!(already_empty.is_dir());
    assert!(home.cached("bare").is_dir());
}

#[test]
fn a_dry_run_lists_what_would_go_and_removes_nothing() {
    let home = Home::with_jobs(
        "dry-run",
        &[job("previews", "previews", "max_age_days = 1")],
    );
    let old = home.file("previews/sub/old", DAY * 3);
    let stdout = stdout_of_success(home.cleanup(&["--dry-run"]));
    assert!(old.exists());
    assert!(
        stdout.contains(&format!("would remove {}", old.display())),
        "{stdout}"
    );
    assert!(
        stdout.contains("previews: would remove 1 file, "),
        "{stdout}"
    );
}

#[test]
fn an_unreadable_sub_folder_fails_the_job_but_the_rest_is_still_pruned() {
    let home = Home::with_jobs("unreadable", &[job("clips", "clips", "max_age_days = 1")]);
    let hidden = home.file("clips/locked/hidden", DAY * 3);
    let stale = home.file("clips/stale", DAY * 3);
    let locked = home.cached("clips/locked");
    fs::set_permissions(&locked, Permissions::from_mode(NO_ACCESS)).unwrap();
    let output = home.cleanup(&[]);
    fs::set_permissions(&locked, Permissions::from_mode(OWNER_ONLY)).unwrap();
    let errors = stderr_of_failure(output);
    assert!(errors.contains("locked"), "{errors}");
    assert!(!stale.exists());
    assert!(hidden.exists());
}

#[test]
fn a_symlinked_job_folder_is_refused_and_its_target_untouched() {
    let home = Home::with_jobs("linked", &[job("linked", "linked", "max_age_days = 1")]);
    let long_ago = SystemTime::now() - DAY * 30;
    let target = write_file(&home.outside("kept"), CONTENTS, long_ago, long_ago);
    symlink(home.outside(""), home.cached("linked")).unwrap();
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(errors.contains("symlink"), "{errors}");
    assert!(target.exists());
}

#[test]
fn an_unknown_key_or_a_repeated_name_skips_only_that_job() {
    let home = Home::with_jobs(
        "bad-jobs",
        &[
            job("typo", "typo", "max_age_days = 1\nmax_ages = 2"),
            job("twice", "first", "max_age_days = 1"),
            job("twice", "second", "max_age_days = 1"),
            job("fine", "fine", "max_age_days = 1"),
        ],
    );
    let in_typo = home.file("typo/old", DAY * 3);
    let in_first = home.file("first/old", DAY * 3);
    let in_second = home.file("second/old", DAY * 3);
    let in_fine = home.file("fine/old", DAY * 3);
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(
        errors.contains("job typo: unknown key max_ages"),
        "{errors}"
    );
    assert!(errors.contains("job twice: another job"), "{errors}");
    assert!(in_typo.exists());
    assert!(!in_first.exists());
    assert!(in_second.exists());
    assert!(!in_fine.exists());
}

#[test]
fn an_override_naming_no_job_only_warns() {
    let home = Home::with_jobs("renamed", &[job("clips", "clips", "max_age_days = 1")]);
    home.settings("[cleanup.renamed]\nmax_files = 3\n");
    let old = home.file("clips/old", DAY * 3);
    let output = home.cleanup(&[]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    stdout_of_success(output);
    assert!(errors.contains("[cleanup.renamed]"), "{errors}");
    assert!(!old.exists());
}

#[test]
fn an_override_with_a_bad_value_skips_only_that_job() {
    let home = Home::with_jobs(
        "bad-override",
        &[
            job("clips", "clips", "max_age_days = 1"),
            job("pages", "pages", "max_age_days = 1"),
        ],
    );
    home.settings("[cleanup.clips]\nmax_age_days = 0\n");
    let clip = home.file("clips/old", DAY * 3);
    let page = home.file("pages/old", DAY * 3);
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(errors.contains("settings.toml, job clips"), "{errors}");
    assert!(clip.exists());
    assert!(!page.exists());
}

#[test]
fn a_model_stays_while_its_unused_marker_is_younger_than_the_limit() {
    let home = Home::with_jobs("young-marker", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let marker = home.state_file("models/model.unused-since", HOUR * 20);
    stdout_of_success(home.cleanup(&[]));
    assert!(model.exists());
    assert!(marker.exists());
}

#[test]
fn a_model_unused_past_the_limit_goes_with_its_marker() {
    let home = Home::with_jobs("old-marker", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let marker = home.state_file("models/model.unused-since", HOUR * 25);
    let neighbour = home.state_file("models/model.onnx.part", DAY * 30);
    let stdout = stdout_of_success(home.cleanup(&[]));
    assert!(!model.exists());
    assert!(!marker.exists());
    assert!(neighbour.exists());
    assert!(home.stated("models").is_dir());
    assert!(stdout.starts_with("model: removed 2 files, "), "{stdout}");
}

#[test]
fn a_model_without_an_unused_marker_stays() {
    let home = Home::with_jobs("no-marker", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    stdout_of_success(home.cleanup(&[]));
    assert!(model.exists());
}

#[test]
fn an_old_marker_left_without_its_model_is_removed() {
    let home = Home::with_jobs("lone-marker", &[unused_model("model", "models")]);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    stdout_of_success(home.cleanup(&[]));
    assert!(!marker.exists());
}

#[test]
fn a_dry_run_names_the_unused_model_and_keeps_it() {
    let home = Home::with_jobs("model-dry-run", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    let stdout = stdout_of_success(home.cleanup(&["--dry-run"]));
    assert!(model.exists());
    assert!(marker.exists());
    assert!(
        stdout.contains(&format!("would remove {}", model.display())),
        "{stdout}"
    );
}

#[test]
fn a_symlinked_model_is_neither_removed_nor_followed_and_its_marker_stays() {
    let home = Home::with_jobs("model-link", &[unused_model("model", "models")]);
    let long_ago = SystemTime::now() - DAY * 30;
    let target = write_file(&home.outside("model.onnx"), CONTENTS, long_ago, long_ago);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    let link = home.stated("models/model.onnx");
    symlink(&target, &link).unwrap();
    stdout_of_success(home.cleanup(&[]));
    assert!(target.exists());
    assert!(fs::symlink_metadata(&link).is_ok());
    assert!(marker.exists());
}

#[test]
fn a_symlinked_model_folder_is_refused_and_its_target_untouched() {
    let home = Home::with_jobs("models-link", &[unused_model("model", "models")]);
    let long_ago = SystemTime::now() - DAY * 30;
    let model = write_file(&home.outside("model.onnx"), CONTENTS, long_ago, long_ago);
    let marker = write_file(
        &home.outside("model.unused-since"),
        CONTENTS,
        long_ago,
        long_ago,
    );
    fs::create_dir_all(home.stated("")).unwrap();
    symlink(home.outside(""), home.stated("models")).unwrap();
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(errors.contains("symlink"), "{errors}");
    assert!(model.exists());
    assert!(marker.exists());
}

#[test]
fn a_model_folder_outside_the_state_folder_is_rejected() {
    let home = Home::with_jobs("model-climbs", &[unused_model("model", "../outside")]);
    let long_ago = SystemTime::now() - DAY * 30;
    let model = write_file(&home.outside("model.onnx"), CONTENTS, long_ago, long_ago);
    write_file(
        &home.outside("model.unused-since"),
        CONTENTS,
        long_ago,
        long_ago,
    );
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(errors.contains("job model"), "{errors}");
    assert!(model.exists());
}

#[test]
fn a_settings_override_can_keep_an_unused_model_longer_but_takes_no_size_limit() {
    let home = Home::with_jobs(
        "model-override",
        &[
            unused_model("kept-longer", "longer"),
            unused_model("sized", "sized"),
        ],
    );
    home.settings(
        "[cleanup.kept-longer]\nmax_age_days = 3\n\n[cleanup.sized]\nmax_megabytes = 50\n",
    );
    let kept_longer = home.state_file("longer/model.onnx", DAY * 30);
    home.state_file("longer/model.unused-since", DAY * 2);
    let sized = home.state_file("sized/model.onnx", DAY * 30);
    home.state_file("sized/model.unused-since", DAY * 2);
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(
        errors.contains("job sized: unknown key max_megabytes"),
        "{errors}"
    );
    assert!(kept_longer.exists());
    assert!(sized.exists());
}

#[test]
fn a_model_used_within_the_last_hour_stays_with_its_marker_and_a_dry_run_agrees() {
    let home = Home::with_jobs("model-grace", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", MINUTE * 10);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    let dry_run = stdout_of_success(home.cleanup(&["--dry-run"]));
    assert!(
        dry_run.starts_with("model: would remove 0 files, "),
        "{dry_run}"
    );
    stdout_of_success(home.cleanup(&[]));
    assert!(model.exists());
    assert!(marker.exists());
}

#[test]
fn reading_the_marker_does_not_postpone_the_delete() {
    let home = Home::with_jobs("marker-read", &[unused_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let now = SystemTime::now();
    let marker = write_file(
        &home.stated("models/model.unused-since"),
        CONTENTS,
        now - MINUTE * 5,
        now - DAY * 2,
    );
    stdout_of_success(home.cleanup(&[]));
    assert!(!model.exists());
    assert!(!marker.exists());
}

#[test]
fn a_marker_that_is_a_symlink_or_a_folder_counts_as_none() {
    let home = Home::with_jobs(
        "odd-markers",
        &[
            unused_model("linked", "linked"),
            unused_model("folder", "folder"),
        ],
    );
    let long_ago = SystemTime::now() - DAY * 30;
    let target = write_file(&home.outside("unused-since"), CONTENTS, long_ago, long_ago);
    let linked_model = home.state_file("linked/model.onnx", DAY * 30);
    let link = home.stated("linked/model.unused-since");
    symlink(&target, &link).unwrap();
    let folder_model = home.state_file("folder/model.onnx", DAY * 30);
    let folder_marker = home.stated("folder/model.unused-since");
    fs::create_dir(&folder_marker).unwrap();
    backdate(&folder_marker, DAY * 30);
    stdout_of_success(home.cleanup(&[]));
    assert!(linked_model.exists());
    assert!(fs::symlink_metadata(&link).is_ok());
    assert!(target.exists());
    assert!(folder_model.exists());
    assert!(folder_marker.is_dir());
}

#[test]
fn a_model_that_is_a_folder_stays_with_its_marker() {
    let home = Home::with_jobs("model-folder", &[unused_model("model", "models")]);
    let inside = home.state_file("models/model.onnx/weights", DAY * 30);
    backdate(&home.stated("models/model.onnx"), DAY * 30);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    stdout_of_success(home.cleanup(&[]));
    assert!(inside.exists());
    assert!(marker.exists());
}

#[test]
fn names_that_clash_or_leave_the_folder_reject_the_job() {
    let home = Home::with_jobs(
        "clashing-names",
        &[
            unused_file("same", "same", MODEL, MODEL, ""),
            unused_file(
                "lock-on-marker",
                "lock",
                MODEL,
                UNUSED_SINCE,
                &format!("lock = \"{UNUSED_SINCE}\"\n"),
            ),
            unused_file("nested", "nested", MODEL, "sub/marker", ""),
        ],
    );
    let model = home.state_file("same/model.onnx", DAY * 30);
    let marker = home.state_file("lock/model.unused-since", DAY * 2);
    let errors = stderr_of_failure(home.cleanup(&[]));
    assert!(
        errors.contains("job same: file and marker name the same file"),
        "{errors}"
    );
    assert!(
        errors.contains("job lock-on-marker: marker and lock name the same file"),
        "{errors}"
    );
    assert!(
        errors.contains("job nested: marker \"sub/marker\""),
        "{errors}"
    );
    assert!(model.exists());
    assert!(marker.exists());
}

#[test]
fn a_lock_held_elsewhere_keeps_the_model_and_its_marker() {
    let home = Home::with_jobs("lock-held", &[locked_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    let lock = home.state_file("models/model.lock", DAY * 2);
    let held = File::open(&lock).unwrap();
    held.lock().unwrap();
    let stdout = stdout_of_success(home.cleanup(&[]));
    drop(held);
    assert!(stdout.starts_with("model: removed 0 files, "), "{stdout}");
    assert!(model.exists());
    assert!(marker.exists());
}

#[test]
fn a_free_lock_lets_the_model_go_and_is_itself_kept() {
    let home = Home::with_jobs("lock-free", &[locked_model("model", "models")]);
    let model = home.state_file("models/model.onnx", DAY * 30);
    let marker = home.state_file("models/model.unused-since", DAY * 2);
    stdout_of_success(home.cleanup(&[]));
    assert!(!model.exists());
    assert!(!marker.exists());
    assert!(home.stated("models/model.lock").is_file());
}
