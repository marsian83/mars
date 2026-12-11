use std::io;
use std::os::fd::AsRawFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::ptr;
use std::task::Context;
use std::task::Poll;
use std::task::ready;
use std::time::Duration;

use mars_link_core::NodeHandle;
use mars_link_proto::BLUETOOTH_PSM;
use tokio::io::AsyncRead;
use tokio::io::AsyncWrite;
use tokio::io::ReadBuf;
use tokio::io::unix::AsyncFd;
use tokio::time;

use crate::readable_fd::readable_fd;

const BTPROTO_L2CAP: libc::c_int = 0;
const BDADDR_LE_PUBLIC: u8 = 1;
const SOL_BLUETOOTH: libc::c_int = 274;
const BT_SNDMTU: libc::c_int = 12;
const BACKLOG: libc::c_int = 4;
const MOST_PER_WRITE: usize = 4 * 1024;
const ACCEPT_AGAIN_AFTER: Duration = Duration::from_secs(1);

#[repr(C)]
struct L2capAddress {
    family: libc::sa_family_t,
    psm: u16,
    device: [u8; 6],
    cid: u16,
    device_kind: u8,
}

struct ChannelStream {
    socket: AsyncFd<OwnedFd>,
    most_sent: usize,
}

pub(crate) async fn listen(node: NodeHandle) {
    let listener = match bound(BLUETOOTH_PSM) {
        Ok(listener) => listener,
        Err(error) => {
            log::warn!("no Bluetooth channel for pairing and links: {error}");
            return;
        }
    };
    loop {
        let stream = match accepted(&listener).await {
            Ok(stream) => stream,
            Err(error) => {
                log::debug!("a Bluetooth channel couldn't be taken: {error}");
                time::sleep(ACCEPT_AGAIN_AFTER).await;
                continue;
            }
        };
        let node = node.clone();
        tokio::spawn(async move {
            if let Ok(Err(error)) = node.accept_bluetooth(Box::new(stream)).await {
                log::info!("a Bluetooth channel opened but brought nothing to answer: {error}");
            }
        });
    }
}

fn bound(psm: u16) -> io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: socket takes no pointers.
    let socket = owned(unsafe {
        libc::socket(
            libc::AF_BLUETOOTH,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            BTPROTO_L2CAP,
        )
    })?;
    let address = L2capAddress {
        family: libc::sa_family_t::try_from(libc::AF_BLUETOOTH).expect("AF_BLUETOOTH is small"),
        psm: psm.to_le(),
        device: [0; 6],
        cid: 0,
        device_kind: BDADDR_LE_PUBLIC,
    };
    let length = libc::socklen_t::try_from(size_of::<L2capAddress>()).expect("an address is small");
    // SAFETY: address is laid out as the kernel's sockaddr_l2 and outlives the call.
    check(unsafe { libc::bind(socket.as_raw_fd(), (&raw const address).cast(), length) })?;
    // SAFETY: listen takes no pointers.
    check(unsafe { libc::listen(socket.as_raw_fd(), BACKLOG) })?;
    readable_fd(socket)
}

async fn accepted(listener: &AsyncFd<OwnedFd>) -> io::Result<ChannelStream> {
    loop {
        let mut ready = listener.readable().await?;
        let accepting = ready.try_io(|listener| {
            // SAFETY: null address pointers ask for no peer address.
            owned(unsafe {
                libc::accept4(
                    listener.as_raw_fd(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                )
            })
        });
        if let Ok(socket) = accepting {
            return ChannelStream::new(socket?);
        }
    }
}

fn owned(fd: libc::c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call that returned fd made it for this caller alone.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl ChannelStream {
    fn new(socket: OwnedFd) -> io::Result<Self> {
        let most_sent = usize::from(send_mtu(&socket)?).clamp(1, MOST_PER_WRITE);
        // SAFETY: an OwnedFd stays open and keeps its number for as long as the AsyncFd owns it.
        let socket = unsafe { AsyncFd::register(socket) }?;
        Ok(Self { socket, most_sent })
    }
}

fn send_mtu(socket: &OwnedFd) -> io::Result<u16> {
    let mut mtu: u16 = 0;
    let mut length = libc::socklen_t::try_from(size_of::<u16>()).expect("two bytes");
    // SAFETY: mtu and length are live locals of the sizes passed.
    check(unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            SOL_BLUETOOTH,
            BT_SNDMTU,
            (&raw mut mtu).cast(),
            &raw mut length,
        )
    })?;
    Ok(mtu)
}

impl AsyncRead for ChannelStream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            let mut ready = ready!(self.socket.poll_read_ready(context))?;
            let unfilled = buffer.initialize_unfilled();
            let reading =
                ready.try_io(|socket| rustix::io::read(socket, &mut *unfilled).map_err(Into::into));
            if let Ok(read) = reading {
                buffer.advance(read?);
                return Poll::Ready(Ok(()));
            }
        }
    }
}

impl AsyncWrite for ChannelStream {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let chunk = &bytes[..bytes.len().min(self.most_sent)];
        loop {
            let mut ready = ready!(self.socket.poll_write_ready(context))?;
            let writing =
                ready.try_io(|socket| rustix::io::write(socket, chunk).map_err(Into::into));
            if let Ok(written) = writing {
                return Poll::Ready(written);
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
