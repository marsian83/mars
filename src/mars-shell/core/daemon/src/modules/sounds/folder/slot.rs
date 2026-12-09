use std::path::Path;
use std::path::PathBuf;

use super::super::events::EventId;
use super::{STEREO, VARIANTS};
use crate::modules::clicks::CutId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Slot {
    Main(EventId),
    Variant(EventId, CutId),
}

impl Slot {
    #[must_use]
    pub(crate) fn event(self) -> EventId {
        match self {
            Slot::Main(event) | Slot::Variant(event, _) => event,
        }
    }

    pub(super) fn stem(self) -> String {
        match self {
            Slot::Main(event) => event.to_string(),
            Slot::Variant(_, cut) => cut.to_string(),
        }
    }

    pub(super) fn dir(self, folder: &Path) -> PathBuf {
        match self {
            Slot::Main(_) => folder.join(STEREO),
            Slot::Variant(event, _) => folder.join(VARIANTS).join(event.as_str()),
        }
    }

    #[must_use]
    pub(crate) fn label(self, theme: &str) -> String {
        match self {
            Slot::Main(event) => format!("{theme}: {event}"),
            Slot::Variant(event, cut) => format!("{theme}: {event} {cut}"),
        }
    }
}
