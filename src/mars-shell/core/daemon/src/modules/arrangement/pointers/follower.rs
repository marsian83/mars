use tokio::sync::mpsc;
use tokio::sync::watch;
use zbus::Connection;

use super::calls::bluetooth_audio_now;
use super::calls::displays_now;
use super::calls::faces_now;
use super::calls::place_pointers;
use super::calls::pointer_sharing_now;
use super::calls::pointers_now;
use super::calls::screens_now;
use super::model::PlaceRow;
use super::model::Seen;
use crate::modules::link::service;
use crate::modules::link::service::Heard;
use crate::modules::link::service::Said;
use crate::modules::link::service::Service;
use crate::modules::link::service::Signals;

#[derive(Clone, Copy)]
struct Stale {
    pointers: bool,
    displays: bool,
    faces: bool,
}

impl Stale {
    const ALL: Stale = Stale {
        pointers: true,
        displays: true,
        faces: true,
    };
    const NONE: Stale = Stale {
        pointers: false,
        displays: false,
        faces: false,
    };
}

pub(super) struct Follower {
    pub(super) seen: mpsc::UnboundedSender<Seen>,
    pub(super) places: watch::Receiver<Option<Vec<PlaceRow>>>,
    pub(super) may_place: bool,
}

impl Follower {
    async fn caught_up(
        &mut self,
        service: &Service,
        owned: bool,
        stale: Stale,
        replace: bool,
    ) -> bool {
        let mut seen = Vec::new();
        if stale.pointers {
            seen.push(Seen::Pointers(if owned {
                pointers_now(service).await
            } else {
                Vec::new()
            }));
            seen.push(Seen::Screens(if owned {
                screens_now(service).await
            } else {
                Vec::new()
            }));
            seen.push(Seen::BluetoothAudio(if owned {
                bluetooth_audio_now(service).await
            } else {
                Vec::new()
            }));
            seen.push(Seen::PointerSharing(if owned {
                pointer_sharing_now(service).await
            } else {
                None
            }));
        }
        if stale.displays {
            seen.push(Seen::Displays(if owned {
                displays_now(service).await
            } else {
                Vec::new()
            }));
        }
        if stale.faces {
            seen.push(Seen::Faces(if owned {
                faces_now(service).await
            } else {
                Vec::new()
            }));
        }
        if seen.into_iter().any(|news| self.seen.send(news).is_err()) {
            return false;
        }
        if replace && owned && self.may_place {
            let rows = self.places.borrow_and_update().clone();
            if let Some(rows) = rows {
                place_pointers(service, &rows).await;
            }
        }
        true
    }

    pub(super) async fn followed(mut self) -> zbus::Result<()> {
        let connection = Connection::session().await?;
        let mut signals = Signals::listen(&connection).await?;
        let service = Service::new(&connection).await?;
        let mut owner = service::owner(&connection).await;
        let mut stale = Stale::ALL;
        let mut replace = true;
        loop {
            if !self
                .caught_up(&service, owner.is_some(), stale, replace)
                .await
            {
                return Ok(());
            }
            stale = Stale::NONE;
            replace = false;
            tokio::select! {
                heard = signals.next() => match heard {
                    None => return Ok(()),
                    Some(Heard::Owner(new)) => {
                        owner = new;
                        stale = Stale::ALL;
                        replace = true;
                    }
                    Some(Heard::Said { sender, said }) if owner.as_ref() == Some(&sender) => {
                        match said {
                            Said::PointersChanged => stale.pointers = true,
                            Said::DisplaysChanged => stale.displays = true,
                            Said::FacesChanged => stale.faces = true,
                            _ => {}
                        }
                    }
                    Some(Heard::Said { .. }) => {}
                },
                changed = self.places.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    replace = true;
                }
            }
        }
    }
}
