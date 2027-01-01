use std::ffi::OsString;
use std::fmt::Display;

use rustix::fs::{AtFlags, RenameFlags};
use rustix::io::Errno;

use super::super::super::files::trash::{Trashed, Untrashable};
use super::super::job::ProblemCode;
use super::super::work::Work;
use super::notes::{note_not_replaced, note_replaced_for_good};
use super::{Placer, Way};
use crate::util::fingerprint::Fingerprint;

#[derive(Debug)]
pub(in super::super) enum Swapped {
    Trashed(Trashed),
    InPlace,
    NotReplaced,
}

enum SwappedBack {
    Fully,
    Partly,
    NewStayed,
}

pub(in super::super) enum Unswapped {
    Refused(Errno),
    Stranded,
}

pub(in super::super) struct Swap<'swap> {
    pub(super) placer: &'swap Placer,
    pub(super) work: &'swap Work,
    pub(super) way: Way<'swap>,
    pub(super) aside: OsString,
}

impl Swap<'_> {
    pub(in super::super) fn old_one(&self) -> Result<Fingerprint, Errno> {
        Fingerprint::read_at(self.way.into, &self.aside)
    }

    #[must_use]
    pub(in super::super) fn settled(self) -> Swapped {
        let old_at = self.way.into.path_of(&self.aside);
        let target = self.way.target_path();
        match self.work.usable_trash(&target) {
            Ok(usable) => match self
                .work
                .info_ahead
                .trashed(self.work, &old_at, &target, &usable)
            {
                Ok(old) => Swapped::Trashed(old),
                Err(why) => self.kept_old(&why),
            },
            Err(Untrashable::NoTrashHere(_)) => self.removed_for_good(),
            Err(why) => self.kept_old(&why),
        }
    }

    fn removed_for_good(&self) -> Swapped {
        match rustix::fs::unlinkat(self.way.into, &self.aside, AtFlags::empty()) {
            Ok(()) => note_replaced_for_good(self.work, &self.way.target_path()),
            Err(error) => {
                self.set_aside(
                    "the old file",
                    &format!(
                        "This place has no Trash and the old file couldn't be removed ({error})"
                    ),
                );
            }
        }
        Swapped::InPlace
    }

    fn kept_old(&self, why: &impl Display) -> Swapped {
        let refused = format!("The file it would replace can't go to the Trash ({why})");
        match self.swapped_back(&refused) {
            SwappedBack::Fully => {
                note_not_replaced(self.work, &self.way.target_path(), why);
                Swapped::NotReplaced
            }
            SwappedBack::NewStayed => Swapped::InPlace,
            SwappedBack::Partly => Swapped::NotReplaced,
        }
    }

    pub(in super::super) fn undone(&self, because: &str) -> bool {
        matches!(self.swapped_back(because), SwappedBack::Fully)
    }

    fn swapped_back(&self, because: &str) -> SwappedBack {
        let into = self.way.into;
        match rustix::fs::renameat_with(
            into,
            &self.aside,
            into,
            self.way.target,
            RenameFlags::EXCHANGE,
        ) {
            Ok(()) if self.returned(because) => SwappedBack::Fully,
            Ok(()) => SwappedBack::Partly,
            Err(error) => {
                let old_at_its_name = self.set_aside(
                    "the old file",
                    &format!("{because}, and it couldn't be put back ({error})"),
                );
                if old_at_its_name {
                    SwappedBack::Partly
                } else {
                    SwappedBack::NewStayed
                }
            }
        }
    }

    pub(super) fn returned(&self, because: &str) -> bool {
        match rustix::fs::renameat_with(
            self.way.into,
            &self.aside,
            self.way.from,
            self.way.name,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => true,
            Err(error) => {
                self.set_aside(
                    "the new one",
                    &format!("{because}, and the new one couldn't go back ({error})"),
                );
                false
            }
        }
    }

    fn set_aside(&self, which: &str, because: &str) -> bool {
        let target = self.way.target_path();
        let visible = self.visible();
        let back_under_its_name = visible.as_ref().is_ok_and(|kept| kept == self.way.target);
        match visible {
            Ok(_) if back_under_its_name => self.work.problem(
                &target,
                ProblemCode::NotReplaced,
                format!("{because}, so {which} is back under its name"),
            ),
            Ok(kept) => self.work.problem(
                &target,
                ProblemCode::KeptBoth,
                format!(
                    "{because}, so {which} is kept as {}",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => self.work.problem(
                &target,
                ProblemCode::Failed,
                format!(
                    "{because}, so {which} is left at {} ({error})",
                    self.way.into.path_of(&self.aside).display()
                ),
            ),
        }
        back_under_its_name
    }

    fn visible(&self) -> Result<OsString, Errno> {
        let into = self.way.into;
        match rustix::fs::renameat_with(
            into,
            &self.aside,
            into,
            self.way.target,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => Ok(self.way.target.to_os_string()),
            Err(Errno::EXIST) => self
                .placer
                .kept_both(into, &self.aside, into, self.way.target),
            Err(error) => Err(error),
        }
    }
}
