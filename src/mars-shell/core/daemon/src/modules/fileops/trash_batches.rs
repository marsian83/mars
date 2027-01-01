use std::io;
use std::path::Path;

use super::super::files::trash::{self, Usable};
use super::job::Halt;
use super::work::Work;

pub(super) enum FirstStep<Stays> {
    Stays(Stays),
    Recorded(trash::Recorded),
    Unrecorded(io::Error),
}

impl<Stays> FirstStep<Stays> {
    pub(super) fn recording(path: &Path, usable: &Usable) -> FirstStep<Stays> {
        trash::recorded(path, path, usable).map_or_else(FirstStep::Unrecorded, FirstStep::Recorded)
    }

    fn recorded(&mut self) -> Option<&mut trash::Recorded> {
        match self {
            FirstStep::Recorded(recorded) => Some(recorded),
            FirstStep::Stays(_) | FirstStep::Unrecorded(_) => None,
        }
    }
}

pub(super) fn trashed_in_batches<Item, Stays>(
    work: &Work,
    items: &[Item],
    first_step: impl Fn(&Item) -> FirstStep<Stays>,
    settled: impl Fn(&Item, FirstStep<Stays>) -> Result<(), Halt>,
) -> Result<(), Halt> {
    let mut left = items;
    while !left.is_empty() {
        work.checkpoint()?;
        let room = work.info_files.for_batch_of(left.len());
        let mut batch = recorded_batch(work, &left[..room.items()], &first_step);
        let recorded = batch.iter_mut().filter_map(FirstStep::recorded);
        trash::made_durable(recorded, &work.hold_up());
        let mut done = 0;
        for (item, step) in left.iter().zip(batch) {
            if work.is_held_up() {
                break;
            }
            settled(item, step)?;
            done += 1;
        }
        left = &left[done..];
    }
    Ok(())
}

fn recorded_batch<Item, Stays>(
    work: &Work,
    items: &[Item],
    first_step: impl Fn(&Item) -> FirstStep<Stays>,
) -> Vec<FirstStep<Stays>> {
    let mut batch = Vec::with_capacity(items.len());
    for item in items {
        if work.is_held_up() {
            break;
        }
        let step = first_step(item);
        let unrecorded = matches!(step, FirstStep::Unrecorded(_));
        batch.push(step);
        if unrecorded {
            break;
        }
    }
    batch
}
