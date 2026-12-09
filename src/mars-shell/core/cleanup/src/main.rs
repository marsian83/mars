mod config;
mod file_name;
mod limits;
mod lock;
mod relative_folder;
mod removal;
mod run;
mod summary;
mod survey;
mod totals;
mod unused_file;
mod xdg;

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::SystemTime;

use config::Job;
use run::Mode;
use xdg::Roots;

const USAGE: &str = "usage: mars-cleanup [--dry-run]";
const DRY_RUN: &str = "--dry-run";
const USAGE_ERROR: u8 = 2;

fn main() -> ExitCode {
    let Some(mode) = mode_from_args() else {
        report(USAGE);
        return ExitCode::from(USAGE_ERROR);
    };
    let (Some(config_dir), Some(roots)) = (xdg::config(), xdg::roots()) else {
        report("HOME isn't set, so there is no config, cache or state folder to use");
        return ExitCode::FAILURE;
    };
    let config = match config::read(&mars_prefix::share(), &config_dir) {
        Ok(config) => config,
        Err(error) => {
            report(&error.to_string());
            return ExitCode::FAILURE;
        }
    };
    for rejected in &config.rejected {
        report(&rejected.to_string());
    }
    for name in &config.unmatched_overrides {
        report(&format!(
            "settings.toml: [cleanup.{name}] names no job in cleanup.toml, so it is ignored"
        ));
    }
    let now = SystemTime::now();
    let mut all_succeeded = config.rejected.is_empty();
    for job in &config.jobs {
        all_succeeded &= job_succeeded(job, &roots, mode, now);
    }
    if all_succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn mode_from_args() -> Option<Mode> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => Some(Mode::Remove),
        [flag] if flag == DRY_RUN => Some(Mode::DryRun),
        _ => None,
    }
}

fn job_succeeded(job: &Job, roots: &Roots, mode: Mode, now: SystemTime) -> bool {
    let outcome = match job.kind.run(roots, mode, now) {
        Ok(outcome) => outcome,
        Err(error) => {
            report(&format!("{}: {error}", job.name));
            return false;
        }
    };
    if mode == Mode::DryRun {
        for file in &outcome.removed {
            show(&summary::would_remove_line(file));
        }
    }
    show(&summary::job_line(&job.name, mode, &outcome));
    for failure in &outcome.failures {
        report(&format!("{}: {failure}", job.name));
    }
    outcome.failures.is_empty()
}

#[expect(
    clippy::print_stdout,
    reason = "the timer's journal keeps one line per job"
)]
fn show(line: &str) {
    println!("{line}");
}

#[expect(
    clippy::print_stderr,
    reason = "errors go to stderr, where the journal marks them as errors"
)]
fn report(text: &str) {
    eprintln!("mars-cleanup: {text}");
}
