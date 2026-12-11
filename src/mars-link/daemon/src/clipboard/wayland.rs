use std::os::fd::AsFd;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::unix::pipe;
use tokio::sync::mpsc;
use tokio::time;
use wayland_client::Connection;
use wayland_client::Dispatch;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_client::event_created_child;
use wayland_client::globals::BindError;
use wayland_client::globals::GlobalList;
use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1::ExtDataControlDeviceV1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1::ExtDataControlOfferV1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1::ExtDataControlSourceV1;

use super::offer::OUR_MARK;
use super::offer::choose;
use super::selection::Copied;
use super::selection::Selected;

const PASTE_LIMIT: Duration = Duration::from_secs(30);

struct Announced {
    offer: ExtDataControlOfferV1,
    types: Vec<String>,
}

struct Given {
    source: ExtDataControlSourceV1,
    bytes: Arc<[u8]>,
}

pub(super) struct Desktop {
    queue: QueueHandle<Self>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    changes: mpsc::UnboundedSender<Selected>,
    announced: Vec<Announced>,
    current: Option<ExtDataControlOfferV1>,
    selection: u64,
    told_any: bool,
    given: Option<Given>,
    finished: bool,
}

impl Desktop {
    pub(super) fn bind(
        globals: &GlobalList,
        queue: &QueueHandle<Self>,
        changes: mpsc::UnboundedSender<Selected>,
        selection: u64,
    ) -> Result<Self, BindError> {
        let manager: ExtDataControlManagerV1 = globals.bind(queue, 1..=1, ())?;
        let seat: WlSeat = globals.bind(queue, 1..=1, ())?;
        let device = manager.get_data_device(&seat, queue, ());
        Ok(Self {
            queue: queue.clone(),
            manager,
            device,
            changes,
            announced: Vec::new(),
            current: None,
            selection,
            told_any: false,
            given: None,
            finished: false,
        })
    }

    pub(super) fn finished(&self) -> bool {
        self.finished
    }

    pub(super) fn selection(&self) -> u64 {
        self.selection
    }

    pub(super) fn receive(&self, selection: u64, mime: String, into: &impl AsFd) -> bool {
        let Some(offer) = self
            .current
            .as_ref()
            .filter(|_| selection == self.selection)
        else {
            return false;
        };
        offer.receive(mime, into.as_fd());
        true
    }

    pub(super) fn set(&mut self, copied: Copied) {
        let source = self.manager.create_data_source(&self.queue, ());
        for mime in copied.types {
            source.offer(mime);
        }
        source.offer(OUR_MARK.to_owned());
        self.device.set_selection(Some(&source));
        let given = Given {
            source,
            bytes: copied.bytes,
        };
        if let Some(before) = self.given.replace(given) {
            before.source.destroy();
        }
    }

    fn take(&mut self, offer: &ExtDataControlOfferV1) -> Option<Announced> {
        let index = self
            .announced
            .iter()
            .position(|announced| announced.offer == *offer)?;
        Some(self.announced.swap_remove(index))
    }

    fn selected(&mut self, offer: Option<&ExtDataControlOfferV1>) {
        let announced = offer.and_then(|offer| self.take(offer));
        let (current, types) = announced
            .map(|announced| (announced.offer, announced.types))
            .unzip();
        if let Some(before) = std::mem::replace(&mut self.current, current) {
            before.destroy();
        }
        self.selection += 1;
        let selected = Selected {
            id: self.selection,
            offer: choose(&types.unwrap_or_default()),
            already_there: !std::mem::replace(&mut self.told_any, true),
        };
        self.changes.send(selected).ok();
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Desktop {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_device_v1::Event;
        match event {
            Event::DataOffer { id } => state.announced.push(Announced {
                offer: id,
                types: Vec::new(),
            }),
            Event::Selection { id } => state.selected(id.as_ref()),
            Event::PrimarySelection { id: Some(id) } => {
                state.take(&id);
                id.destroy();
            }
            Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(Desktop, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for Desktop {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some(announced) = state
                .announced
                .iter_mut()
                .find(|announced| announced.offer == *offer)
        {
            announced.types.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for Desktop {
    fn event(
        state: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_source_v1::Event;
        let Some(given) = state.given.as_ref().filter(|given| given.source == *source) else {
            return;
        };
        match event {
            Event::Send { fd, .. } => {
                tokio::spawn(paste(Arc::clone(&given.bytes), fd));
            }
            Event::Cancelled => {
                state.given = None;
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Desktop {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Desktop {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for Desktop {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: ext_data_control_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

async fn paste(bytes: Arc<[u8]>, into: OwnedFd) {
    let pasted = async {
        let mut into = pipe::Sender::from_owned_fd(into)?;
        into.write_all(&bytes).await
    };
    match time::timeout(PASTE_LIMIT, pasted).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::debug!("pasting a device's copy: {error}"),
        Err(_) => log::debug!("pasting a device's copy: the app stopped reading"),
    }
}
