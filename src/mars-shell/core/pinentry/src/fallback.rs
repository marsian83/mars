use std::env;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

const PINENTRY: &str = "/usr/bin/pinentry";
const FELL_BACK: &str = "MARS_PINENTRY_FELL_BACK";

pub(crate) fn run() -> ExitCode {
    let _not_there = Command::new(PINENTRY)
        .args(env::args_os().skip(1))
        .env(FELL_BACK, "1")
        .exec();
    ExitCode::FAILURE
}
