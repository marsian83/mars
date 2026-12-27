use std::io;
use std::time::Duration;

use mars_link_core::NodeHandle;
use tokio::sync::watch;
use tokio::time;

use crate::bluetooth::BluetoothRoute;
use crate::bluetooth_channel;

const TRIES_AGAIN_AFTER: Duration = Duration::from_millis(500);

pub(crate) async fn follow(
    mut in_front: watch::Receiver<bool>,
    node: NodeHandle,
    bluetooth: Option<BluetoothRoute>,
) {
    loop {
        if in_front.wait_for(|front| *front).await.is_err() {
            return;
        }
        let listener = tokio::select! {
            listener = once_free(bluetooth_channel::listen) => listener,
            _ = in_front.wait_for(|front| !*front) => continue,
        };
        if let Some(bluetooth) = &bluetooth {
            bluetooth.take_up();
        }
        let serving = async {
            if let Some(listener) = &listener {
                bluetooth_channel::serve(listener, &node).await;
            }
            std::future::pending::<()>().await;
        };
        tokio::select! {
            () = serving => {}
            _ = in_front.wait_for(|front| !*front) => {}
        }
        if let Some(bluetooth) = &bluetooth {
            bluetooth.let_go().await;
        }
    }
}

async fn once_free<T>(mut listen: impl FnMut() -> io::Result<T>) -> Option<T> {
    let mut waiting = false;
    loop {
        match listen() {
            Ok(listener) => return Some(listener),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                if !waiting {
                    log::info!("Bluetooth is still held by another person's session");
                    waiting = true;
                }
                time::sleep(TRIES_AGAIN_AFTER).await;
            }
            Err(error) => {
                log::warn!("no Bluetooth channel for pairing and links: {error}");
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_channel_another_session_holds_is_waited_for() {
        let mut tries = 0;
        let listener = once_free(|| {
            tries += 1;
            if tries < 4 {
                Err(io::Error::from(io::ErrorKind::AddrInUse))
            } else {
                Ok("the channel")
            }
        });
        assert_eq!(listener.await, Some("the channel"));
        assert_eq!(tries, 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_computer_without_bluetooth_channels_goes_on_without_one() {
        let mut tries = 0;
        let listener = once_free(|| -> io::Result<()> {
            tries += 1;
            Err(io::Error::from(io::ErrorKind::Unsupported))
        });
        assert_eq!(listener.await, None);
        assert_eq!(tries, 1);
    }
}
