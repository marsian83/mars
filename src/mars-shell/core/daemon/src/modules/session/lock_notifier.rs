use std::io;

use crate::util::wayland;
use crate::util::wayland::Connection;
use crate::util::wayland::Interface;

const NOTIFIER_INTERFACE: Interface = Interface {
    name: "hyprland_lock_notifier_v1",
    version: 1,
};

const NOTIFIER: u32 = wayland::FIRST_FREE_OBJECT;
const NOTIFICATION: u32 = NOTIFIER + 1;
const TOLD_IF_LOCKED: u32 = NOTIFICATION + 1;

const NOTIFIER_GET_LOCK_NOTIFICATION: u16 = 1;

const NOTIFICATION_LOCKED: u16 = 0;
const NOTIFICATION_UNLOCKED: u16 = 1;

pub(super) async fn follow(mut report_locked: impl FnMut(bool)) -> io::Result<()> {
    let mut connection = Connection::open().await?;
    connection.bind(NOTIFIER_INTERFACE, NOTIFIER).await?;
    connection
        .request(NOTIFIER, NOTIFIER_GET_LOCK_NOTIFICATION, &[NOTIFICATION])
        .await?;
    connection.sync(TOLD_IF_LOCKED).await?;
    let mut is_known = false;
    loop {
        let event = connection.next_event().await?;
        let locked = match (event.object, event.opcode) {
            (NOTIFICATION, NOTIFICATION_LOCKED) => Some(true),
            (NOTIFICATION, NOTIFICATION_UNLOCKED) => Some(false),
            (TOLD_IF_LOCKED, wayland::CALLBACK_DONE) if !is_known => Some(false),
            _ => None,
        };
        if let Some(locked) = locked {
            is_known = true;
            report_locked(locked);
        }
    }
}
