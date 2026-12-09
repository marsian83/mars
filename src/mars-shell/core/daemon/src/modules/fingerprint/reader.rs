use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::util::sysfs;
use crate::util::uevent::Uevent;

const USB_DEVICES: &str = "sys/bus/usb/devices";
const KNOWN_READERS: &str = "usr/lib/udev/hwdb.d/60-autosuspend-fingerprint-reader.hwdb";
const MAKER_FILE: &str = "manufacturer";
const VENDOR_FILE: &str = "idVendor";
const PRODUCT_FILE: &str = "idProduct";
const SUPPORTED_HEADING: &str = "# Supported by";
const UNSUPPORTED_HEADING: &str = "# Known unsupported devices";
const MATCH_PREFIX: &str = "usb:v";
const PRODUCT_MARK: char = 'p';
const HEX_DIGITS: usize = 4;
const HEX: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct UsbId {
    vendor: u16,
    product: u16,
}

impl fmt::Display for UsbId {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:04x}:{:04x}", self.vendor, self.product)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ReaderKind {
    #[default]
    None,
    Supported,
    Unsupported,
}

impl ReaderKind {
    fn as_str(self) -> &'static str {
        match self {
            ReaderKind::None => "none",
            ReaderKind::Supported => "supported",
            ReaderKind::Unsupported => "unsupported",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Listing {
    pub(super) kind: ReaderKind,
    pub(super) usb: Option<UsbId>,
}

impl Listing {
    #[must_use]
    pub(super) fn listed(self) -> bool {
        self.kind != ReaderKind::None
    }

    #[must_use]
    pub(super) fn confirmed(self, by: Option<Confirming>) -> Listing {
        match by {
            Some(Confirming { usb, serves: true }) => Listing {
                kind: ReaderKind::Supported,
                usb: Some(usb),
            },
            Some(Confirming { serves: false, .. }) | None => self,
        }
    }

    #[must_use]
    pub(super) fn to_json(self) -> Value {
        json!({
            "reader": self.kind.as_str(),
            "usb": self.usb.map(|usb| usb.to_string()),
            "listed": self.listed(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Confirming {
    pub(super) usb: UsbId,
    pub(super) serves: bool,
}

impl Confirming {
    #[must_use]
    pub(super) fn asked(usb: UsbId) -> Confirming {
        Confirming { usb, serves: false }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct KnownReaders {
    modified: Option<SystemTime>,
    supported: HashSet<UsbId>,
    unsupported: HashSet<UsbId>,
}

pub(super) struct Scan {
    pub(super) listing: Listing,
    pub(super) unconfirmed: Option<UsbId>,
    pub(super) known: Arc<KnownReaders>,
}

impl KnownReaders {
    fn parse(hwdb: &str) -> KnownReaders {
        let mut known = KnownReaders::default();
        let mut kind = ReaderKind::None;
        for line in hwdb.lines() {
            if line.starts_with(SUPPORTED_HEADING) {
                kind = ReaderKind::Supported;
            } else if line.starts_with(UNSUPPORTED_HEADING) {
                kind = ReaderKind::Unsupported;
            } else if let Some(usb) = matched_id(line) {
                match kind {
                    ReaderKind::Supported => known.supported.insert(usb),
                    ReaderKind::Unsupported => known.unsupported.insert(usb),
                    ReaderKind::None => false,
                };
            }
        }
        known
    }

    fn kind_of(&self, usb: UsbId) -> ReaderKind {
        if self.supported.contains(&usb) {
            ReaderKind::Supported
        } else if self.unsupported.contains(&usb) {
            ReaderKind::Unsupported
        } else {
            ReaderKind::None
        }
    }
}

fn matched_id(line: &str) -> Option<UsbId> {
    let ids = line.strip_prefix(MATCH_PREFIX)?;
    let (vendor, rest) = ids.split_at_checked(HEX_DIGITS)?;
    let product = rest.strip_prefix(PRODUCT_MARK)?.get(..HEX_DIGITS)?;
    Some(UsbId {
        vendor: u16::from_str_radix(vendor, HEX).ok()?,
        product: u16::from_str_radix(product, HEX).ok()?,
    })
}

fn hex_file(path: &Path) -> Option<u16> {
    u16::from_str_radix(fs::read_to_string(path).ok()?.trim(), HEX).ok()
}

struct Plugged {
    folder: PathBuf,
    usb: UsbId,
}

fn plugged_in(root: &Path) -> Vec<Plugged> {
    let mut folders: Vec<PathBuf> = fs::read_dir(root.join(USB_DEVICES))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .filter_map(|folder| {
            let usb = UsbId {
                vendor: hex_file(&folder.join(VENDOR_FILE))?,
                product: hex_file(&folder.join(PRODUCT_FILE))?,
            };
            Some(Plugged { folder, usb })
        })
        .collect()
}

fn known_readers(root: &Path, kept: Option<Arc<KnownReaders>>) -> Arc<KnownReaders> {
    let hwdb = root.join(KNOWN_READERS);
    let modified = fs::metadata(&hwdb).and_then(|file| file.modified()).ok();
    if let Some(kept) = kept.filter(|kept| kept.modified == modified) {
        return kept;
    }
    let mut known = KnownReaders::parse(&fs::read_to_string(&hwdb).unwrap_or_default());
    known.modified = modified;
    Arc::new(known)
}

#[must_use]
pub(super) fn scan(root: &Path, kept: Option<Arc<KnownReaders>>) -> Scan {
    let known = known_readers(root, kept);
    let plugged = plugged_in(root);
    let listing = [ReaderKind::Supported, ReaderKind::Unsupported]
        .into_iter()
        .find_map(|wanted| {
            let found = plugged
                .iter()
                .find(|plugged| known.kind_of(plugged.usb) == wanted)?;
            Some(Listing {
                kind: wanted,
                usb: Some(found.usb),
            })
        })
        .unwrap_or_default();
    let unconfirmed = match listing.kind {
        ReaderKind::Unsupported => listing.usb,
        ReaderKind::Supported | ReaderKind::None => None,
    };
    Scan {
        listing,
        unconfirmed,
        known,
    }
}

#[must_use]
pub(super) fn maker(root: &Path, usb: UsbId) -> Option<String> {
    let plugged = plugged_in(root)
        .into_iter()
        .find(|plugged| plugged.usb == usb)?;
    sysfs::text(&plugged.folder.join(MAKER_FILE)).filter(|maker| !maker.is_empty())
}

#[must_use]
pub(super) fn is_usb_device_change(uevent: &Uevent) -> bool {
    uevent.field("SUBSYSTEM") == Some("usb")
        && uevent.field("DEVTYPE") == Some("usb_device")
        && matches!(uevent.field("ACTION"), Some("add" | "remove"))
}

#[cfg(test)]
mod tests;
