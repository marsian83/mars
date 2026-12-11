mod asking;
mod connecting;
mod core_asker;
mod fallback;
mod options;
mod session;
mod settings;
mod wire;

use std::io;
use std::process::ExitCode;

use rustix::process::{self, DumpableBehavior, Resource, Rlimit};

use crate::core_asker::CoreAsker;
use crate::session::Session;

fn main() -> ExitCode {
    let Some(client) = connecting::connect() else {
        return fallback::run();
    };
    keep_memory_private();
    let asker = CoreAsker::new(client, io::stdin());
    match Session::new(io::stdin().lock(), io::stdout().lock(), asker).run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn keep_memory_private() {
    process::set_dumpable_behavior(DumpableBehavior::NotDumpable).ok();
    let no_dump = Rlimit {
        current: Some(0),
        maximum: Some(0),
    };
    process::setrlimit(Resource::Core, no_dump).ok();
}
