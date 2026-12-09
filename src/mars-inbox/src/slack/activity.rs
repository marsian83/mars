use crate::lock::lock;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Result, bail};
use log::{debug, info};
use serde_json::json;
use tokio::sync::watch;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{
    self, ExtIdleNotificationV1,
};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

use super::Sl;

const IDLE_AFTER: Duration = Duration::from_mins(5);
const FIRST_INPUT: Duration = Duration::from_secs(1);
const TICKLE_EVERY: Duration = Duration::from_mins(4);

type Idle = Option<bool>;

struct Watcher {
    idle: watch::Sender<Idle>,
    first_input: Option<ExtIdleNotificationV1>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Idle,
    FirstInput,
}

impl Watcher {
    fn known(&mut self, idle: bool) {
        self.idle.send_replace(Some(idle));
        if let Some(first_input) = self.first_input.take() {
            first_input.destroy();
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Watcher {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Watcher {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Watcher {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotifierV1,
        _: <ExtIdleNotifierV1 as Proxy>::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, Notice> for Watcher {
    fn event(
        watcher: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        notice: &Notice,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match (notice, event) {
            (Notice::Idle, ext_idle_notification_v1::Event::Idled) => watcher.known(true),
            (_, ext_idle_notification_v1::Event::Resumed) => watcher.known(false),
            _ => {}
        }
    }
}

fn watch_idle(idle: watch::Sender<Idle>) -> Result<()> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        bail!("no Wayland display");
    }
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Watcher>(&connection)?;
    let handle = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=1, ())?;
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 1..=2, ())?;
    let notify = |timeout: Duration, notice: Notice| {
        let timeout = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        if notifier.version() >= 2 {
            notifier.get_input_idle_notification(timeout, &seat, &handle, notice)
        } else {
            notifier.get_idle_notification(timeout, &seat, &handle, notice)
        }
    };
    let _idle = notify(IDLE_AFTER, Notice::Idle);
    let first_input = Some(notify(FIRST_INPUT, Notice::FirstInput));
    let mut watcher = Watcher { idle, first_input };
    loop {
        queue.blocking_dispatch(&mut watcher)?;
    }
}

pub(super) fn start(sl: &Arc<Sl>) {
    let (tx, mut rx) = watch::channel::<Idle>(None);
    let started = std::thread::Builder::new().name("idle".into()).spawn(move || {
        if let Err(e) = watch_idle(tx) {
            info!("whether you're at the laptop isn't known ({e:#}): Slack is never told you're active");
        }
    });
    if let Err(e) = started {
        info!("watching for idle: {e}");
        return;
    }
    let sl = Arc::downgrade(sl);
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICKLE_EVERY);
        every.tick().await;
        loop {
            tokio::select! {
                changed = rx.changed() => {
                    let Some(sl) = sl.upgrade() else { return };
                    if changed.is_err() {
                        sl.at_laptop.store(false, Ordering::Relaxed);
                        return;
                    }
                    let here = *rx.borrow_and_update() == Some(false);
                    debug!("at the laptop: {here}");
                    if sl.at_laptop.swap(here, Ordering::Relaxed) != here && here {
                        tickle(&sl);
                        every.reset();
                    }
                }
                _ = every.tick() => {
                    let Some(sl) = sl.upgrade() else { return };
                    tickle(&sl);
                }
            }
        }
    });
}

pub(super) fn tickle(sl: &Sl) {
    if sl.at_laptop.load(Ordering::Relaxed) && lock(&sl.availability).away_by_hand() == Some(false)
    {
        sl.send_frame(&json!({"type": "tickle"}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use tokio::sync::mpsc;

    #[test]
    fn a_tickle_goes_only_while_you_are_at_the_laptop_and_not_away_by_hand() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        let (tx, mut rx) = mpsc::unbounded_channel();
        *sl.outbox.lock().unwrap() = Some(tx);
        tickle(&sl);
        assert!(
            rx.try_recv().is_err(),
            "nothing said yet of whether you're here"
        );
        sl.at_laptop.store(true, Ordering::Relaxed);
        tickle(&sl);
        assert!(
            rx.try_recv().is_err(),
            "nor while Slack hasn't said whether you set yourself away"
        );
        super::super::availability::set_away_by_hand(&sl, false);
        tickle(&sl);
        assert_eq!(rx.try_recv().unwrap(), r#"{"type":"tickle"}"#);
        super::super::availability::set_away_by_hand(&sl, true);
        tickle(&sl);
        assert!(rx.try_recv().is_err());
    }
}
