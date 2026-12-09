use std::time::Duration;
use std::time::Instant;

use wayland_client::Connection;
use wayland_client::EventQueue;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_client::globals::GlobalList;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_protocols::ext::image_capture_source::v1::client::ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1;
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;

use super::super::StreamError;
use super::super::wayland::Capturing;
use super::super::wayland::Constraints;

const OUTPUT_WAIT: Duration = Duration::from_secs(3);
const OUTPUT_RETRY: Duration = Duration::from_millis(100);
const CONSTRAINTS_WAIT: Duration = Duration::from_secs(3);
const OUTPUT_VERSION: u32 = 4;

pub(super) struct Globals {
    pub(super) sources: ExtOutputImageCaptureSourceManagerV1,
    pub(super) copies: ExtImageCopyCaptureManagerV1,
    pub(super) shm: WlShm,
    pub(super) dmabuf: Option<ZwpLinuxDmabufV1>,
    pub(super) seat: Option<WlSeat>,
    pub(super) pointers: Option<ZwlrVirtualPointerManagerV1>,
}

pub(super) struct Link {
    pub(super) connection: Connection,
    pub(super) list: GlobalList,
    pub(super) queue: EventQueue<Capturing>,
    pub(super) qh: QueueHandle<Capturing>,
    pub(super) state: Capturing,
}

impl Link {
    pub(super) fn open() -> Result<Self, StreamError> {
        let connection = Connection::connect_to_env()?;
        let (list, queue) = registry_queue_init::<Capturing>(&connection).map_err(wayland_error)?;
        let qh = queue.handle();
        Ok(Link {
            connection,
            list,
            queue,
            qh,
            state: Capturing::default(),
        })
    }

    pub(super) fn roundtrip(&mut self) -> Result<(), StreamError> {
        self.queue
            .roundtrip(&mut self.state)
            .map_err(wayland_error)?;
        Ok(())
    }
}

pub(super) fn wayland_error(error: impl std::fmt::Display) -> StreamError {
    StreamError::Wayland(error.to_string())
}

pub(super) fn bind_globals(
    list: &GlobalList,
    qh: &QueueHandle<Capturing>,
) -> Result<Globals, StreamError> {
    Ok(Globals {
        sources: list
            .bind(qh, 1..=1, ())
            .map_err(|_| StreamError::Missing("ext-output-image-capture-source"))?,
        copies: list
            .bind(qh, 1..=1, ())
            .map_err(|_| StreamError::Missing("ext-image-copy-capture"))?,
        shm: list
            .bind(qh, 1..=1, ())
            .map_err(|_| StreamError::Missing("wl_shm"))?,
        dmabuf: list.bind(qh, 3..=4, ()).ok(),
        seat: list.bind(qh, 1..=1, ()).ok(),
        pointers: list.bind(qh, 1..=2, ()).ok(),
    })
}

pub(super) fn find_output(link: &mut Link, name: &str) -> Result<WlOutput, StreamError> {
    let started = Instant::now();
    let mut bound: Vec<u32> = Vec::new();
    let mut outputs: Vec<WlOutput> = Vec::new();
    loop {
        let fresh: Vec<(u32, u32)> = link.list.contents().with_list(|globals| {
            globals
                .iter()
                .filter(|global| global.interface == WlOutput::interface().name)
                .filter(|global| !bound.contains(&global.name))
                .map(|global| (global.name, global.version))
                .collect()
        });
        for (global, version) in fresh {
            bound.push(global);
            let output =
                link.list
                    .registry()
                    .bind(global, version.min(OUTPUT_VERSION), &link.qh, ());
            outputs.push(output);
        }
        link.roundtrip()?;
        let named = |output: &&WlOutput| {
            link.state
                .output_names
                .get(&output.id())
                .is_some_and(|named| named == name)
        };
        if let Some(output) = outputs.iter().find(named) {
            return Ok(output.clone());
        }
        if started.elapsed() >= OUTPUT_WAIT {
            return Err(StreamError::NoOutput(name.to_owned()));
        }
        std::thread::sleep(OUTPUT_RETRY);
    }
}

pub(super) fn wait_for_constraints(link: &mut Link) -> Result<Constraints, StreamError> {
    let started = Instant::now();
    loop {
        link.roundtrip()?;
        if link.state.stopped {
            return Err(StreamError::Gone);
        }
        if let Some(constraints) = &link.state.constraints {
            return Ok(constraints.clone());
        }
        if started.elapsed() >= CONSTRAINTS_WAIT {
            return Err(StreamError::Missing("buffer constraints"));
        }
        std::thread::sleep(OUTPUT_RETRY);
    }
}
