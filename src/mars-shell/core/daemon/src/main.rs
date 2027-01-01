mod conn;
mod front;
mod listen;
mod loop_watch;
mod modules;
mod role_check;
mod supervisor;
mod systemd;

use std::fs;
use std::io::Write as _;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use mars_core_kit::{EXIT_PANICKED, hang_up, hooks, hub, mailbox, module, options, stall, util};
use rustix::process;
use rustix::process::Signal;
use tokio::signal::unix::{SignalKind, signal};

use crate::module::Host;
use crate::options::Options;
use crate::role_check::RoleCheck;
use crate::systemd::Systemd;

const PRIVATE_DIR_MODE: u32 = 0o700;

const BLOCKING_THREAD_KEEP_ALIVE: Duration = Duration::from_secs(10);
const STALL_LIMIT: Duration = Duration::from_secs(1);
const EXIT_FAILED: i32 = 1;
const EXIT_BAD_USAGE: i32 = 2;

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == util::helper::SUBCOMMAND)
    {
        util::helper_child::serve(help);
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == modules::idle::PRINT_DEFAULT_STEPS)
    {
        print_default_idle_steps();
    }
    let systemd = Systemd::take_from_env();
    let opts = options_or_exit();
    env_logger::Builder::from_env(env_logger::Env::new().filter_or("MARS_CORE_LOG", "info"))
        .format_timestamp_millis()
        .init();
    if opts.die_with_parent
        && let Err(error) = process::set_parent_process_death_signal(Some(Signal::TERM))
    {
        log::warn!("can't follow the parent's death: {error}");
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .thread_keep_alive(BLOCKING_THREAD_KEEP_ALIVE)
        .build()
        .expect("a tokio runtime");
    let ran = std::panic::catch_unwind(AssertUnwindSafe(|| runtime.block_on(run(opts, systemd))));
    let code = match ran {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            log::error!("{error:#}");
            EXIT_FAILED
        }
        Err(_reported_by_the_panic_hook) => EXIT_PANICKED,
    };
    hang_up::on_all_but_files_and_folders();
    std::process::exit(code);
}

fn print_default_idle_steps() -> ! {
    let text = modules::idle::default_steps_text();
    let mut out = std::io::stdout().lock();
    let code = match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => EXIT_FAILED,
    };
    std::process::exit(code);
}

#[expect(
    clippy::print_stderr,
    reason = "bad usage is reported before the log exists"
)]
fn options_or_exit() -> Options {
    let checked = Options::from_args().and_then(|opts| opts.check_writes().map(|()| opts));
    let opts = checked.unwrap_or_else(|error| {
        eprintln!("mars-core: {error}\n\n{}", options::USAGE);
        std::process::exit(EXIT_BAD_USAGE);
    });
    if let Err(error) = opts.export_env() {
        eprintln!(
            "mars-core: making {}'s scratch dirs: {error}",
            opts.dir.display()
        );
        std::process::exit(EXIT_FAILED);
    }
    opts
}

async fn run(opts: Options, systemd: Systemd) -> anyhow::Result<()> {
    let opts = Arc::new(opts);
    fs::create_dir_all(&opts.dir).with_context(|| format!("creating {}", opts.dir.display()))?;
    util::file_mode::set_mode(&opts.dir, PRIVATE_DIR_MODE)?;
    let mut fds = systemd.listen_fds();
    let pidfile = listen::Pidfile::claim(&opts.pidfile)?;
    let (core_fd, front_fd) = (fds.remove("core"), fds.remove("front"));
    let (core_activated, front_activated) = (core_fd.is_some(), front_fd.is_some());
    let listener = listen::bind(&opts.socket, core_fd)?;
    let front = front::bind(&opts, front_fd)?;

    let hub = hub::Hub::new(&opts);
    let registry = modules::for_profile(&opts)?;
    hub.declare_core_topics();
    for module in &registry {
        hub.declare_module(module);
    }
    stall::start_checker(opts.stall_check, STALL_LIMIT);
    let host = Arc::new(Host {
        hub: hub.clone(),
        opts: Arc::clone(&opts),
    });
    modules::mark_modules_of_off_features(&opts);
    modules::set_how_dates_and_times_read(&opts);
    for module in registry {
        supervisor::start(module, Arc::clone(&host));
    }
    stall::spawn("front", front::serve(front, hub.clone()));
    let role_check = RoleCheck::for_profile(opts.profile);
    stall::spawn("listen", listen::serve(listener, hub.clone(), role_check));
    systemd.ready();
    log::info!(
        "{} profile, socket {}{}",
        opts.profile.name(),
        opts.socket.display(),
        if opts.observe { ", observe mode" } else { "" }
    );

    wait_for_signal().await;
    log::info!("stopping");
    modules::put_back_before_exit(&opts).await;
    listen::cleanup(&opts.socket, core_activated);
    front::cleanup(&opts, front_activated);
    drop(pidfile);
    Ok(())
}

async fn wait_for_signal() {
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM handler");
    let mut interrupt = signal(SignalKind::interrupt()).expect("SIGINT handler");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

fn help(request: util::helper_child::Request) {
    if mars_core_storage::modules::storage::helps_with(&request.op) {
        mars_core_storage::modules::storage::help(request);
    } else {
        mars_core_files::modules::helper_ops::run(request);
    }
}

#[cfg(test)]
mars_core_testkit::dead_mount_holder_test!();
