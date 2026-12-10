// Copyright (c) 2026 Anton Hvornum (MIT License)

use crate::BootNumber;
use crate::FirmwareSnapshot;
use crate::OurEntry;
use crate::SnapshotError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change<T> {
    Keep,
    Set(T),
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restore {
    pub boot_next: Change<BootNumber>,
    pub delete_entry: Option<BootNumber>,
    pub boot_order: Change<Vec<BootNumber>>,
    pub timeout: Change<u16>,
    pub left_alone: Option<BootNumber>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difference {
    EntryChanged(BootNumber),
    EntryGone(BootNumber),
    CreatedStillThere(BootNumber),
    OrderDiffers,
    NextDiffers,
    TimeoutDiffers,
}

impl Restore {
    pub fn toward(
        before: &FirmwareSnapshot,
        now: &FirmwareSnapshot,
        created: Option<BootNumber>,
        ours: &OurEntry,
    ) -> Result<Self, SnapshotError> {
        let next_before = restorable_next(before)?;
        let boot_next = match (next_before, now.next()?) {
            (Some(wanted), Some(current)) if wanted == current => Change::Keep,
            (Some(wanted), _) => Change::Set(wanted),
            (None, Some(_)) => Change::Delete,
            (None, None) => Change::Keep,
        };
        let ours_now = created
            .filter(|number| !before.entries.contains_key(number))
            .filter(|number| now.entries.contains_key(number));
        let (delete_entry, left_alone) = match ours_now {
            Some(number)
                if now
                    .option(number)
                    .is_some_and(|option| ours.is_ours(&option)) =>
            {
                (Some(number), None)
            }
            Some(number) => (None, Some(number)),
            None => (None, None),
        };
        let boot_order = if same_order(before, now)? {
            Change::Keep
        } else if before.boot_order.is_some() {
            Change::Set(before.order()?)
        } else {
            Change::Delete
        };
        let timeout = match (before.timeout_seconds()?, now.timeout_seconds()?) {
            (Some(wanted), Some(current)) if wanted == current => Change::Keep,
            (Some(wanted), _) => Change::Set(wanted),
            (None, Some(_)) => Change::Delete,
            (None, None) => Change::Keep,
        };
        Ok(Self {
            boot_next,
            delete_entry,
            boot_order,
            timeout,
            left_alone,
        })
    }
}

pub fn differences(
    before: &FirmwareSnapshot,
    after: &FirmwareSnapshot,
    created: Option<BootNumber>,
) -> Result<Vec<Difference>, SnapshotError> {
    let mut found = Vec::new();
    for (number, variable) in &before.entries {
        match after.entries.get(number) {
            None => found.push(Difference::EntryGone(*number)),
            Some(now) if now != variable => found.push(Difference::EntryChanged(*number)),
            Some(_) => {}
        }
    }
    if let Some(number) = created
        && !before.entries.contains_key(&number)
        && after.entries.contains_key(&number)
    {
        found.push(Difference::CreatedStillThere(number));
    }
    if !same_order(before, after)? {
        found.push(Difference::OrderDiffers);
    }
    if restorable_next(before)? != after.next()? {
        found.push(Difference::NextDiffers);
    }
    if before.timeout_seconds()? != after.timeout_seconds()? {
        found.push(Difference::TimeoutDiffers);
    }
    Ok(found)
}

fn same_order(first: &FirmwareSnapshot, second: &FirmwareSnapshot) -> Result<bool, SnapshotError> {
    Ok(first.boot_order.is_some() == second.boot_order.is_some()
        && first.order()? == second.order()?)
}

fn restorable_next(before: &FirmwareSnapshot) -> Result<Option<BootNumber>, SnapshotError> {
    Ok(before
        .next()?
        .filter(|number| before.entries.contains_key(number)))
}
