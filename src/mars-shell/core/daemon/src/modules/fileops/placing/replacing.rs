use rustix::fs::RenameFlags;
use rustix::io::Errno;

use super::super::super::files::trash::{Untrashable, Usable};
use super::super::job::{ItemError, ProblemCode};
use super::super::removing;
use super::super::work::Work;
use super::notes::{note_not_replaced, note_replaced_for_good, put_back};
use super::swap::{Swap, Swapped, Unswapped};
use super::{Placed, Placer, Way};

impl Placer {
    pub(super) fn replaced(&self, work: &Work, way: Way<'_>) -> Result<Placed, ItemError> {
        Ok(match self.replaced_by(work, way)? {
            Swapped::Trashed(old) => Placed::Replaced {
                name: way.target.to_os_string(),
                old,
            },
            Swapped::InPlace => Placed::Named(way.target.to_os_string()),
            Swapped::NotReplaced => {
                match removing::remove_tree(way.from, way.name, None) {
                    Ok(())
                    | Err(ItemError::Problem {
                        code: ProblemCode::Gone,
                        ..
                    }) => {}
                    Err(error) => return Err(error),
                }
                Placed::NotReplaced
            }
        })
    }

    pub(in super::super) fn replaced_by(
        &self,
        work: &Work,
        way: Way<'_>,
    ) -> Result<Swapped, ItemError> {
        match self.swapped(work, way) {
            Ok(swap) => Ok(swap.settled()),
            Err(Unswapped::Stranded) => Ok(Swapped::NotReplaced),
            Err(Unswapped::Refused(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)) => {
                self.replaced_without_exchange(work, way)
            }
            Err(Unswapped::Refused(error)) => Err(error.into()),
        }
    }

    pub(in super::super) fn replaced_without_exchange(
        &self,
        work: &Work,
        way: Way<'_>,
    ) -> Result<Swapped, ItemError> {
        let target = way.target_path();
        match work.usable_trash(&target) {
            Ok(usable) => Ok(self.trashed_then_renamed(work, way, &usable)),
            Err(Untrashable::NoTrashHere(_)) => {
                rustix::fs::renameat(way.from, way.name, way.into, way.target)?;
                note_replaced_for_good(work, &target);
                Ok(Swapped::InPlace)
            }
            Err(why) => {
                note_not_replaced(work, &target, &why);
                Ok(Swapped::NotReplaced)
            }
        }
    }

    fn trashed_then_renamed(&self, work: &Work, way: Way<'_>, usable: &Usable) -> Swapped {
        let target = way.target_path();
        work.journal_replacing(&target);
        let old = match work.trashed(&target, usable) {
            Ok(old) => old,
            Err(why) => {
                work.journal_replaced();
                note_not_replaced(work, &target, &why);
                return Swapped::NotReplaced;
            }
        };
        let renamed = self.renamed(way.from, way.name, way.into, way.target);
        if let Err(error) = &renamed {
            put_back(
                work,
                &old,
                &format!("The new one couldn't take the name ({error})"),
            );
        }
        work.journal_replaced();
        match renamed {
            Ok(()) => Swapped::Trashed(old),
            Err(_) => Swapped::NotReplaced,
        }
    }

    pub(in super::super) fn swapped<'swap>(
        &'swap self,
        work: &'swap Work,
        way: Way<'swap>,
    ) -> Result<Swap<'swap>, Unswapped> {
        let Way {
            from,
            name,
            into,
            target,
        } = way;
        let aside = self.aside_name(target);
        work.journal_temp_folder(&into.path);
        rustix::fs::renameat_with(from, name, into, &aside, RenameFlags::NOREPLACE)
            .map_err(Unswapped::Refused)?;
        let swap = Swap {
            placer: self,
            work,
            way,
            aside,
        };
        match rustix::fs::renameat_with(into, &swap.aside, into, target, RenameFlags::EXCHANGE) {
            Ok(()) => Ok(swap),
            Err(error) => {
                if swap.returned(&format!("It couldn't take the name ({error})")) {
                    Err(Unswapped::Refused(error))
                } else {
                    Err(Unswapped::Stranded)
                }
            }
        }
    }
}
