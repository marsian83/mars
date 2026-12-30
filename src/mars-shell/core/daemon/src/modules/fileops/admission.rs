use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};

use tokio::task::{JoinError, JoinHandle};

use super::super::files::places;
use super::super::files::trash::MountTable;
use super::archive_edits;
use super::compressing;
use super::extracting;
use super::job::{JobKind, Request};
use super::lane::Lane;
use super::mounts::{self, FILE_SYSTEM_LIMIT};
use super::plan;
use super::renaming;
use crate::mailbox::CmdError;

type Checked = (Result<Option<Lane>, CmdError>, Option<PathBuf>, Request);

pub(super) struct Admission {
    pub verdict: Result<Option<Lane>, CmdError>,
    pub place: Option<PathBuf>,
    pub request: Request,
    pub hung: Option<Hung>,
}

pub(super) struct Hung<T = Checked> {
    pub tops: Vec<PathBuf>,
    pub check: JoinHandle<T>,
}

#[derive(Default)]
pub(super) struct StuckTops(HashMap<PathBuf, usize>);

impl StuckTops {
    pub(super) fn admission(
        &self,
        request: Request,
    ) -> Result<impl Future<Output = Admission> + use<>, CmdError> {
        if self.waits_on(paths_of(&request)) {
            return Err(no_answer());
        }
        Ok(admitted_in_time(request))
    }

    #[must_use]
    pub(super) fn waits_on(&self, paths: impl IntoIterator<Item = impl AsRef<Path>>) -> bool {
        !self.0.is_empty()
            && stallable_tops_of(paths)
                .iter()
                .any(|top| self.0.contains_key(top))
    }

    pub(super) fn hung(&mut self, tops: &[PathBuf]) {
        for top in tops {
            *self.0.entry(top.clone()).or_default() += 1;
        }
    }

    pub(super) fn answered(&mut self, tops: &[PathBuf]) {
        for top in tops {
            if let Some(left) = self.0.get_mut(top) {
                *left -= 1;
                if *left == 0 {
                    self.0.remove(top);
                }
            }
        }
    }
}

pub(super) fn no_answer() -> CmdError {
    CmdError::unavailable("That place didn't answer in time".into())
}

fn broken_check() -> CmdError {
    CmdError::new(
        "failed",
        "It couldn't be checked: the shell hit an internal error".into(),
    )
}

async fn admitted_in_time(request: Request) -> Admission {
    let checking = request.clone();
    let check = tokio::task::spawn_blocking(move || checked(checking));
    let answered = answered_unless_stalled(check, paths_of(&request)).await;
    let (verdict, place, request, hung) = match answered {
        Ok(Ok((verdict, place, checked))) => (verdict, place, checked, None),
        Ok(Err(_)) => (Err(broken_check()), None, request, None),
        Err(hung) => (Err(no_answer()), None, request, Some(hung)),
    };
    Admission {
        verdict,
        place,
        request,
        hung,
    }
}

pub(super) async fn answered_unless_stalled<T>(
    mut check: JoinHandle<T>,
    paths: impl IntoIterator<Item = impl AsRef<Path>>,
) -> Result<Result<T, JoinError>, Hung<T>> {
    if let Ok(answered) = tokio::time::timeout(FILE_SYSTEM_LIMIT, &mut check).await {
        return Ok(answered);
    }
    let tops = stallable_tops_of(paths);
    if tops.is_empty() {
        return Ok(check.await);
    }
    Err(Hung { tops, check })
}

fn checked(mut checking: Request) -> Checked {
    if checking.kind == JobKind::Rename {
        let verdict = renaming::admitted(&checking).map(|()| None);
        return (verdict, None, checking);
    }
    if checking.kind == JobKind::Compress
        && let Err(error) = compressing::refuse_several_folders(&checking)
    {
        return (Err(error), None, checking);
    }
    if checking.retrying {
        let kind = checking.kind;
        checking.sources.retain(|source| !is_gone(kind, source));
    }
    if let Err(error) = archive_edits::routed(&mut checking) {
        return (Err(error), None, checking);
    }
    if checking.kind == JobKind::Copy
        && checking
            .sources
            .iter()
            .any(|source| extracting::is_inside_an_archive(source))
    {
        checking.kind = JobKind::Extract;
    }
    let place = checking.into.as_deref().and_then(places::place_holding);
    let verdict = plan::admitted(&checking);
    if verdict.is_ok() && !checking.retrying {
        checking.print_the_chosen_items();
    }
    (verdict, place, checking)
}

fn is_gone(kind: JobKind, source: &Path) -> bool {
    source
        .symlink_metadata()
        .is_err_and(|error| match error.kind() {
            io::ErrorKind::NotFound => true,
            io::ErrorKind::NotADirectory => kind != JobKind::Extract,
            _ => false,
        })
}

fn paths_of(request: &Request) -> impl Iterator<Item = &PathBuf> {
    let trashes = request.trashed.iter().map(|item| &item.trash);
    request.sources.iter().chain(&request.into).chain(trashes)
}

#[must_use]
pub(super) fn stallable_tops_of(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Vec<PathBuf> {
    let table = MountTable::read();
    let mut tops: Vec<PathBuf> = paths
        .into_iter()
        .filter_map(|path| mounts::stallable_top_in(&table, path.as_ref()))
        .collect();
    tops.sort();
    tops.dedup();
    tops
}
