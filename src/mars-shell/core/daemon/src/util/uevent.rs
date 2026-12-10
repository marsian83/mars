use std::io;
use std::os::fd::OwnedFd;
use std::time::Duration;

use rustix::io::Errno;
use rustix::net::{self, AddressFamily, RecvFlags, SocketType, netlink};
use tokio::io::unix::AsyncFd;
use tokio::time;

const KERNEL_BROADCAST_GROUP: u32 = 1;
const MESSAGE_MOST_BYTES: usize = 8192;
const FIELD_SEPARATOR: u8 = 0;
pub const USB: &[u8] = b"SUBSYSTEM=usb\0";

pub struct Uevents(AsyncFd<OwnedFd>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uevent {
    fields: Vec<(String, String)>,
}

impl Uevent {
    #[must_use]
    pub fn parse(message: &[u8]) -> Uevent {
        let fields = message
            .split(|byte| *byte == FIELD_SEPARATOR)
            .filter_map(|field| {
                let field = String::from_utf8_lossy(field);
                let (key, value) = field.split_once('=')?;
                Some((key.to_string(), value.to_string()))
            })
            .collect();
        Uevent { fields }
    }

    #[must_use]
    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

impl Uevents {
    pub fn open() -> io::Result<Uevents> {
        let fd = net::socket_with(
            AddressFamily::NETLINK,
            SocketType::DGRAM,
            net::SocketFlags::NONBLOCK | net::SocketFlags::CLOEXEC,
            Some(netlink::KOBJECT_UEVENT),
        )?;
        net::bind(
            &fd,
            &netlink::SocketAddrNetlink::new(0, KERNEL_BROADCAST_GROUP),
        )?;
        Ok(Uevents(super::readable_fd(fd)?))
    }

    pub async fn event(&self, needle: &[u8], settle: Duration) -> io::Result<()> {
        loop {
            let mut guard = self.0.readable().await?;
            let hit = drain_any_carrying(guard.get_inner(), needle);
            guard.clear_ready();
            if hit {
                time::sleep(settle).await;
                drain_any_carrying(self.0.get_ref(), needle);
                return Ok(());
            }
        }
    }

    pub async fn messages_carrying(&self, needle: &[u8]) -> io::Result<Vec<Uevent>> {
        loop {
            let mut guard = self.0.readable().await?;
            let read = drained_carrying(guard.get_inner(), needle);
            guard.clear_ready();
            if !read.is_empty() {
                return Ok(read);
            }
        }
    }
}

enum Received<'buf> {
    Whole(&'buf [u8]),
    Cut,
    Drained,
    Failed(Errno),
}

fn received<'buf>(fd: &OwnedFd, buf: &'buf mut [u8; MESSAGE_MOST_BYTES]) -> Received<'buf> {
    loop {
        match net::recv(fd, &mut buf[..], RecvFlags::DONTWAIT | RecvFlags::TRUNC) {
            Ok((_, length)) if length > MESSAGE_MOST_BYTES => return Received::Cut,
            Ok((length, _)) => return Received::Whole(&buf[..length]),
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => return Received::Drained,
            Err(error) => return Received::Failed(error),
        }
    }
}

fn drained_carrying(fd: &OwnedFd, needle: &[u8]) -> Vec<Uevent> {
    let mut buf = [0u8; MESSAGE_MOST_BYTES];
    let mut read = Vec::new();
    loop {
        match received(fd, &mut buf) {
            Received::Whole(message) if contains(message, needle) => {
                read.push(Uevent::parse(message));
            }
            Received::Whole(_) => {}
            Received::Cut => log::debug!("uevents: a message past {MESSAGE_MOST_BYTES} bytes"),
            Received::Drained => return read,
            Received::Failed(error) => {
                log::debug!("uevents: {error}");
                return read;
            }
        }
    }
}

fn drain_any_carrying(fd: &OwnedFd, needle: &[u8]) -> bool {
    let mut buf = [0u8; MESSAGE_MOST_BYTES];
    let mut hit = false;
    loop {
        match received(fd, &mut buf) {
            Received::Whole(message) => hit |= contains(message, needle),
            Received::Cut => hit = true,
            Received::Drained => return hit,
            Received::Failed(_) => return true,
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kernel_message_reads_as_its_fields_after_the_header() {
        let message = b"add@/devices/pci0000:00/usb3/3-1\0ACTION=add\0DEVPATH=/devices/pci0000:00/usb3/3-1\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0PRODUCT=46d/c52b/1211\0SEQNUM=5123\0";
        let uevent = Uevent::parse(message);
        assert_eq!(uevent.field("ACTION"), Some("add"));
        assert_eq!(uevent.field("SUBSYSTEM"), Some("usb"));
        assert_eq!(uevent.field("DEVTYPE"), Some("usb_device"));
        assert_eq!(uevent.field("PRODUCT"), Some("46d/c52b/1211"));
        assert_eq!(uevent.field("DRIVER"), None);
    }

    #[test]
    fn the_subsystem_needle_ends_at_its_separator() {
        assert!(contains(
            b"ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0",
            USB
        ));
        assert!(!contains(b"ACTION=add\0SUBSYSTEM=usbmisc\0", USB));
    }

    #[test]
    fn a_message_longer_than_any_uevent_is_dropped_whole() {
        let (sender, receiver) = net::socketpair(
            AddressFamily::UNIX,
            SocketType::DGRAM,
            net::SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        let mut long = vec![b'x'; MESSAGE_MOST_BYTES + 1];
        long[..USB.len()].copy_from_slice(USB);
        net::send(&sender, &long, net::SendFlags::empty()).unwrap();
        net::send(
            &sender,
            b"ACTION=add\0SUBSYSTEM=usb\0",
            net::SendFlags::empty(),
        )
        .unwrap();
        let read = drained_carrying(&receiver, USB);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].field("ACTION"), Some("add"));
    }
}
