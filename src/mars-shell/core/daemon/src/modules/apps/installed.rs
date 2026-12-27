use std::convert::Infallible;
use std::future;

use mars_pacman::{LISTED_BY_A_CHECKOUT, OwnPackages};
use serde_json::Value;
use tokio::sync::watch::error::RecvError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::module::Ctx;
use crate::util::desktop::{self, INSTALLED_APPS_TOPIC};
use crate::util::{finished, installed_package, sleep_until, system_root, xdg};
use packages::Packages;
use watch::{InstallsWatch, QUIET};

mod packages;
mod rows;
#[cfg(test)]
mod tests;
mod watch;

pub(super) async fn kept_listed(ctx: &Ctx) -> Result<Infallible, RecvError> {
    let mut followed = ctx
        .hub
        .subscribed(INSTALLED_APPS_TOPIC)
        .expect("the module declares its topic before it runs");
    followed.mark_changed();
    let mut watch: Option<InstallsWatch> = None;
    let mut reading: Option<JoinHandle<Vec<Value>>> = None;
    let mut due = None;
    let mut has_read = false;
    loop {
        tokio::select! {
            changed = followed.changed() => {
                changed?;
                let wanted = *followed.borrow_and_update();
                watch = wanted.then(InstallsWatch::start);
                due = wanted.then(Instant::now);
                has_read = false;
            }
            () = next_change(watch.as_mut()) => due = Some(Instant::now() + QUIET),
            () = sleep_until(due), if reading.is_none() => {
                due = None;
                let pacman_runs = watch.as_ref().is_some_and(InstallsWatch::pacman_runs);
                if !(has_read && pacman_runs) {
                    has_read = true;
                    reading = Some(tokio::task::spawn_blocking(rows_now));
                }
            }
            rows = finished(reading.as_mut()) => {
                reading = None;
                match rows {
                    Ok(rows) if *followed.borrow() => ctx.list(INSTALLED_APPS_TOPIC, rows),
                    Ok(_) => {}
                    Err(error) => log::warn!("apps: listing what is installed: {error}"),
                }
            }
        }
    }
}

async fn next_change(watch: Option<&mut InstallsWatch>) {
    match watch {
        Some(watch) => Box::pin(watch.changed()).await,
        None => future::pending().await,
    }
}

fn rows_now() -> Vec<Value> {
    let pacman_db = installed_package::pacman_database(&system_root());
    let own = OwnPackages::read(&pacman_db, &xdg::state().join(LISTED_BY_A_CHECKOUT));
    let packages = Packages::read(&installed_package::local_database(&pacman_db));
    rows::rows(
        &desktop::installed_apps(),
        &packages,
        &own,
        &desktop::current_desktops(),
    )
}
