use mars_install_proto::Availability;
use mars_install_proto::BesideKind;
use mars_install_proto::Disk;
use mars_install_proto::Partition;
use mars_install_proto::PlanKind;
use mars_install_proto::Region;
use mars_install_proto::ShrinkCheckStatus;

use crate::engine_view::ShrinkCheck;
use crate::format;
use crate::words;
use crate::words::disk;

pub(crate) const SIZE_STEP: u64 = 8_000_000_000;
pub(crate) const SIZE_LEAP: u64 = 64_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionId {
    Shrink(u32),
    Free(u64),
    Whole,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OptionKind {
    Shrink(ShrinkOffer),
    Free(Region),
    Whole,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShrinkOffer {
    pub(crate) partition: u32,
    pub(crate) name: String,
    pub(crate) size_bytes: u64,
    pub(crate) keep_least: u64,
    pub(crate) keep_most: u64,
    pub(crate) needs_check: bool,
}

impl ShrinkOffer {
    #[must_use]
    pub(crate) fn mars_least(&self) -> u64 {
        self.size_bytes.saturating_sub(self.keep_most)
    }

    #[must_use]
    pub(crate) fn mars_most(&self) -> u64 {
        self.size_bytes.saturating_sub(self.keep_least)
    }

    #[must_use]
    pub(crate) fn settled(&self, bytes: u64) -> u64 {
        let stepped = bytes.saturating_add(SIZE_STEP / 2) / SIZE_STEP * SIZE_STEP;
        stepped.clamp(self.mars_least(), self.mars_most().max(self.mars_least()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiskOption {
    pub(crate) kind: OptionKind,
    pub(crate) title: String,
    pub(crate) sub: String,
    pub(crate) usable: bool,
}

impl DiskOption {
    #[must_use]
    pub(crate) fn id(&self) -> OptionId {
        match &self.kind {
            OptionKind::Shrink(offer) => OptionId::Shrink(offer.partition),
            OptionKind::Free(region) => OptionId::Free(region.start_bytes),
            OptionKind::Whole => OptionId::Whole,
        }
    }

    #[must_use]
    pub(crate) fn plan_kind(&self, mars_bytes: u64) -> PlanKind {
        match &self.kind {
            OptionKind::Shrink(offer) => PlanKind::Shrink {
                partition: offer.partition,
                keeps_bytes: offer.size_bytes.saturating_sub(mars_bytes),
            },
            OptionKind::Free(region) => PlanKind::FreeSpace { region: *region },
            OptionKind::Whole => PlanKind::Whole,
        }
    }

    #[must_use]
    pub(crate) fn shrink(&self) -> Option<&ShrinkOffer> {
        match &self.kind {
            OptionKind::Shrink(offer) => Some(offer),
            OptionKind::Free(_) | OptionKind::Whole => None,
        }
    }
}

#[must_use]
pub(crate) fn options_of(entry: &Disk, check: Option<&ShrinkCheck>) -> Vec<DiskOption> {
    let mut found = Vec::new();
    for offer in &entry.beside {
        let refusal = refusal_words(&offer.availability);
        let usable = refusal.is_none();
        match offer.kind {
            BesideKind::Shrink {
                partition,
                min_keep_bytes,
                max_keep_bytes,
                needs_check,
            } => {
                let part = entry
                    .partitions
                    .iter()
                    .find(|part| part.number == Some(partition));
                let name = part.map_or_else(|| disk::UNNAMED.to_owned(), words::contents_name);
                let checked = check
                    .filter(|check| check.disk == entry.id && check.partition == partition)
                    .map(|check| &check.status);
                let (keep_least, keep_most, still_needs_check) = match checked {
                    Some(ShrinkCheckStatus::Clean {
                        min_keep_bytes,
                        max_keep_bytes,
                    }) => (*min_keep_bytes, *max_keep_bytes, false),
                    _ => (min_keep_bytes, max_keep_bytes, needs_check),
                };
                found.push(DiskOption {
                    title: disk::beside(&name),
                    sub: refusal.unwrap_or_else(|| disk::beside_sub(&name)),
                    usable,
                    kind: OptionKind::Shrink(ShrinkOffer {
                        partition,
                        size_bytes: part.map_or(0, |part| part.size_bytes),
                        name,
                        keep_least,
                        keep_most,
                        needs_check: still_needs_check,
                    }),
                });
            }
            BesideKind::FreeSpace { region } => found.push(DiskOption {
                kind: OptionKind::Free(region),
                title: disk::FREE.to_owned(),
                sub: refusal.unwrap_or_else(|| disk::free_sub(&format::bytes(region.size_bytes))),
                usable,
            }),
        }
    }
    let whole_refusal = refusal_words(&entry.whole);
    found.push(DiskOption {
        kind: OptionKind::Whole,
        title: disk::WHOLE.to_owned(),
        usable: whole_refusal.is_none(),
        sub: whole_refusal.unwrap_or_else(|| {
            disk::whole_sub(
                &lost_names(&entry.partitions),
                &format::bytes(entry.size_bytes),
            )
        }),
    });
    found
}

fn refusal_words(availability: &Availability) -> Option<String> {
    match availability {
        Availability::Available => None,
        Availability::Refused { why } => Some(words::refusal(why)),
    }
}

fn lost_names(partitions: &[Partition]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for system in partitions.iter().filter_map(|part| part.system.as_ref()) {
        if !names.contains(&system.name.as_str()) {
            names.push(&system.name);
        }
    }
    names.join(", ")
}

#[must_use]
pub(crate) fn has_room(entry: &Disk) -> bool {
    matches!(entry.whole, Availability::Available)
        || entry
            .beside
            .iter()
            .any(|offer| matches!(offer.availability, Availability::Available))
}
