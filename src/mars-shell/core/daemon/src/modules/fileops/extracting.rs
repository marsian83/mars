use std::borrow::Cow;
use std::cell::LazyCell;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fs::Mode;
use rustix::io::Errno;
use serde_json::json;
use tokio::runtime::Handle;

use super::super::files::archive::Inside;
use super::super::files::archive::path::{
    parent_of, split_for_extract, split_from_wire, unpacked_name,
};
use super::super::files::archive::unpack::bomb_limit;
use super::super::files::mime::MimeDb;
use super::super::files::naming;
use super::archive_calls::{EXITS_WITH_THE_CALL, answer_of, called};
use super::clash_list::Clash;
use super::job::{Halt, ItemError, LandedAs, Phase, ProblemCode, Request};
use super::lane::Lane;
use super::mounts::{self, MountKind};
use super::plan;
use super::progress::Totals;
use super::staging::{keep_undoable, landed_numbered, settle_sources, staging_folder};
use super::tree_copy::{Copier, landed_folder};
use super::tree_move;
use super::walking::{Folder, MADE_FOLDER};
use super::work::Work;
use crate::mailbox::CmdError;
use crate::modules::helper_ops;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper::{Call, Helper, HelperError};
use crate::util::wire_path::wire_path;

const SPLIT_LIMIT: Duration = Duration::from_secs(2);
const USUAL_UMASK: u32 = 0o022;
const LEFT_OUT: [(&str, &str); 2] = [
    (
        "refused",
        "entries would have landed outside their folder and were left out",
    ),
    (
        "lost_links",
        "links were left out: the file they link to couldn't be found in the archive",
    ),
];

struct Picked {
    archive: PathBuf,
    inner: Vec<String>,
    strip: String,
    identity: Fingerprint,
    stream_as: Option<String>,
}

impl Picked {
    fn is_whole(&self) -> bool {
        self.inner.iter().any(String::is_empty)
    }

    fn picks(&self) -> Vec<&str> {
        if self.is_whole() {
            return Vec::new();
        }
        self.inner.iter().map(String::as_str).collect()
    }

    fn bytes(&self) -> u64 {
        self.identity.size()
    }
}

type Split = Option<(Inside, Option<Fingerprint>)>;

fn split_here(sources: &[PathBuf]) -> Vec<Split> {
    let mime = MimeDb::installed();
    sources
        .iter()
        .map(|source| {
            let inside = split_for_extract(source, &mime)?;
            let identity = Fingerprint::read_through_links(&inside.archive).ok();
            Some((inside, identity))
        })
        .collect()
}

fn split_in_helper(runtime: &Handle, sources: &[PathBuf]) -> Result<Vec<Split>, HelperError> {
    let paths: Vec<_> = sources.iter().map(|source| wire_path(source)).collect();
    let done = runtime.block_on(async {
        Helper::spawn(helper_ops::program(), EXITS_WITH_THE_CALL)?
            .call("archives.split", json!({ "paths": paths }))?
            .answer_within(SPLIT_LIMIT)
            .await
    })?;
    Ok(done["found"]
        .as_array()
        .map(|found| found.iter().map(split_from_wire).collect())
        .unwrap_or_default())
}

fn splits(work: &Work) -> Option<Vec<Split>> {
    let sources = &work.request.sources;
    let stallable = sources
        .iter()
        .any(|source| mounts::stallable_top(source).is_some());
    let Some(runtime) = work.runtime.as_ref().filter(|_| stallable) else {
        return Some(split_here(sources));
    };
    match split_in_helper(runtime, sources) {
        Ok(found) => Some(found),
        Err(error) => {
            let msg = match error {
                HelperError::TimedOut => "That place didn't answer in time".to_string(),
                other => other.to_string(),
            };
            for source in sources {
                work.problem(source, ProblemCode::Failed, msg.clone());
            }
            None
        }
    }
}

fn picked(work: &Work) -> Option<Picked> {
    let mut found: Option<Picked> = None;
    let mime = LazyCell::new(MimeDb::installed);
    let splits = splits(work)?;
    for (source, split) in work.request.sources.iter().zip(splits) {
        let Some((inside, identity)) = split else {
            work.problem(
                source,
                ProblemCode::Gone,
                "It isn't in the archive any more".into(),
            );
            continue;
        };
        let Some(identity) = identity else {
            work.problem(
                source,
                ProblemCode::Unreadable,
                "The archive can't be read".into(),
            );
            continue;
        };
        let strip = parent_of(&inside.inner).to_string();
        let stream_as = inside
            .archive
            .file_name()
            .and_then(OsStr::to_str)
            .filter(|_| inside.inner.is_empty())
            .and_then(|name| unpacked_name(&mime, name));
        match &mut found {
            None => {
                found = Some(Picked {
                    archive: inside.archive,
                    inner: vec![inside.inner],
                    strip,
                    identity,
                    stream_as,
                });
            }
            Some(picked) if picked.archive == inside.archive && picked.strip == strip => {
                picked.inner.push(inside.inner);
            }
            Some(_) => work.problem(
                source,
                ProblemCode::Failed,
                "Items come out of one archive folder at a time".into(),
            ),
        }
    }
    found
}

pub(super) fn admitted(request: &Request) -> Result<Option<Lane>, CmdError> {
    let into = request
        .into
        .as_deref()
        .ok_or_else(|| CmdError::bad_request("into: a folder".into()))?;
    let target = rustix::fs::stat(into)
        .map_err(|_| CmdError::not_found(format!("{} isn't there", into.display())))?;
    if !rustix::fs::FileType::from_raw_mode(target.st_mode).is_dir() {
        return Err(CmdError::not_found(format!(
            "{} isn't a folder",
            into.display()
        )));
    }
    let mime = MimeDb::installed();
    let source = request
        .sources
        .first()
        .ok_or_else(|| CmdError::bad_request("sources: at least one".into()))?;
    let inside = split_for_extract(source, &mime)
        .ok_or_else(|| CmdError::not_found(format!("{} isn't in an archive", source.display())))?;
    let archive = rustix::fs::stat(&inside.archive)
        .map_err(|_| CmdError::not_found(format!("{} isn't there", inside.archive.display())))?;
    Ok(Some(Lane {
        source_device: archive.st_dev,
        target_device: target.st_dev,
        archive: None,
    }))
}

pub(super) fn refuse_changes_inside(request: &Request) -> Result<(), CmdError> {
    match request
        .sources
        .iter()
        .find(|source| is_inside_an_archive(source))
    {
        Some(source) => Err(CmdError::new(
            "read_only",
            format!(
                "{} is inside an archive, which can't be changed",
                source.display()
            ),
        )),
        None => Ok(()),
    }
}

#[must_use]
pub(super) fn is_inside_an_archive(path: &Path) -> bool {
    matches!(rustix::fs::lstat(path), Err(Errno::NOTDIR))
}

pub(super) fn extract_all(work: &Work) -> Result<(), Halt> {
    work.enter(Phase::Scanning);
    let failures = work.failure_count();
    let Some(into_path) = work.request.into.clone() else {
        return Ok(());
    };
    let into = match Folder::open(&into_path) {
        Ok(into) => into,
        Err(error) => return work.noted(&into_path, Err(ItemError::from(error))),
    };
    let Some(picked) = picked(work) else {
        return Ok(());
    };
    let Some(archive_name) = picked.archive.file_name().map(OsStr::to_os_string) else {
        return Ok(());
    };
    let mut copier = Copier::new(work, MountKind::of(&into_path));
    copier.list_contents_where_no_trash(&into_path);
    let staging = match staging_folder(&mut copier, &into, &archive_name) {
        Ok(staging) => staging,
        Err(error) => return work.noted(&into_path, Err(error)),
    };
    let mut landed = None;
    let placed = unpacked(work, &picked, &into_path.join(&staging)).and_then(|unpacked| {
        if !unpacked {
            return Ok(());
        }
        let placing = placed_out(&mut copier, &picked, &into, &staging, &archive_name);
        work.noted(&into_path, placing.map(|wrapped| landed = wrapped))
    });
    keep_undoable(&mut copier, &picked.archive);
    let cleaned = copier.placer.clean_up();
    settle_sources(
        work,
        failures,
        landed.as_ref(),
        placed.and_then(|()| work.noted(&into_path, cleaned)),
    )
}

fn unpacked(work: &Work, picked: &Picked, staging: &Path) -> Result<bool, Halt> {
    work.progress.set_totals(Totals {
        items: picked.inner.len() as u64,
        bytes: picked.bytes(),
    });
    work.enter(Phase::Running);
    let Some(runtime) = work.runtime.as_ref() else {
        work.problem(
            &picked.archive,
            ProblemCode::Failed,
            "No helper can run here".into(),
        );
        return Ok(false);
    };
    let mut password = work.unlocked.password_of(picked.identity);
    loop {
        let args = json!({
            "archive": wire_path(&picked.archive),
            "into": wire_path(staging),
            "picks": picked.picks(),
            "strip": picked.strip,
            "stream_as": picked.stream_as,
            "limit": bomb_limit(picked.bytes()),
            "password": password,
        });
        let call = match called(runtime, "archives.extract", args, EXITS_WITH_THE_CALL) {
            Ok(call) => call,
            Err(error) => {
                work.problem(&picked.archive, ProblemCode::Failed, error.to_string());
                return Ok(false);
            }
        };
        let asked = password.is_some();
        match followed(work, runtime, call, picked, asked)? {
            Followed::Unpacked => return Ok(true),
            Followed::Failed => return Ok(false),
            Followed::Locked => {
                let Some(text) = work.password(&picked.archive)? else {
                    work.problem(
                        &picked.archive,
                        ProblemCode::Encrypted,
                        "It needs its password".into(),
                    );
                    return Ok(false);
                };
                password = Some(text);
            }
        }
    }
}

enum Followed {
    Unpacked,
    Failed,
    Locked,
}

fn followed(
    work: &Work,
    runtime: &Handle,
    call: Call,
    picked: &Picked,
    asked: bool,
) -> Result<Followed, Halt> {
    let archive_bytes = picked.bytes();
    let mut unlocking = asked;
    let answer = answer_of(work, runtime, call, |note| {
        if std::mem::take(&mut unlocking) {
            work.password_taken();
        }
        let bytes = note.share_of(archive_bytes);
        work.progress.settle(Totals { items: 0, bytes });
    })?;
    if unlocking && answer.is_ok() {
        work.password_taken();
    }
    match answer {
        Err(failure) if failure.code == "encrypted" => Ok(Followed::Locked),
        Err(failure) if failure.code == "no_space" => Err(Halt::NoSpace),
        Err(failure) => {
            work.problem(&picked.archive, problem_code(&failure.code), failure.msg);
            Ok(Followed::Failed)
        }
        Ok(done) => {
            for (left_out, why) in LEFT_OUT {
                if let Some(count) = done[left_out].as_u64().filter(|count| *count > 0) {
                    work.problem(
                        &picked.archive,
                        ProblemCode::Refused,
                        format!("{count} {why}"),
                    );
                }
            }
            Ok(Followed::Unpacked)
        }
    }
}

fn problem_code(code: &str) -> ProblemCode {
    match code {
        "bomb" => ProblemCode::Bomb,
        "unreadable" => ProblemCode::Unreadable,
        _ => ProblemCode::Failed,
    }
}

fn placed_out(
    copier: &mut Copier<'_>,
    picked: &Picked,
    into: &Folder,
    staging_name: &OsStr,
    archive_name: &OsStr,
) -> Result<Option<LandedAs>, ItemError> {
    let work = copier.work;
    let staging = into.child(staging_name)?;
    let names = staging.names()?;
    let one_folder = names.len() == 1 && staging.child(&names[0]).is_ok();
    if !picked.is_whole() || one_folder || picked.stream_as.is_some() {
        moved_out(copier, picked, &staging, &names, into)?;
        return Ok(None);
    }
    let partly_landed = work
        .request
        .sources
        .iter()
        .find_map(|source| work.request.landed_as(source));
    let Some(landed) = partly_landed else {
        rustix::fs::fchmod(&staging, usual_folder_mode())?;
        return landed_numbered(
            copier,
            into,
            staging_name,
            into,
            &wrapping_name(archive_name),
        );
    };
    if let Some(wrapping) = landed_folder(work, landed) {
        moved_out(copier, picked, &staging, &names, &wrapping)?;
    }
    Ok(Some(landed.clone()))
}

fn moved_out(
    copier: &mut Copier<'_>,
    picked: &Picked,
    staging: &Folder,
    names: &[OsString],
    target: &Folder,
) -> Result<(), ItemError> {
    let work = copier.work;
    let mut clashes = Vec::new();
    for name in names {
        clashes.extend(plan::clashes_on_return(work, staging, name, target, name)?);
    }
    let answers = work.answers_to(&picked.archive, &clashes, |clash| {
        in_the_archive(clash, staging, picked)
    })?;
    copier.answers = Cow::Owned(answers);
    for name in names {
        work.checkpoint()?;
        tree_move::move_item(copier, staging, name, target)?;
    }
    work.progress.settle(Totals {
        items: picked.inner.len() as u64,
        bytes: picked.bytes(),
    });
    Ok(())
}

fn in_the_archive(clash: &Clash, staging: &Folder, picked: &Picked) -> Clash {
    let mut shown = clash.clone();
    if let Ok(rest) = clash.source.path.strip_prefix(staging.path()) {
        shown.source.path = picked.archive.join(&picked.strip).join(rest);
    }
    shown
}

fn usual_folder_mode() -> Mode {
    let umask = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Umask:"))
                .and_then(|mask| u32::from_str_radix(mask.trim(), 8).ok())
        })
        .unwrap_or(USUAL_UMASK);
    Mode::from_raw_mode(MADE_FOLDER & !umask)
}

fn wrapping_name(archive_name: &OsStr) -> OsString {
    OsString::from(naming::stem(&archive_name.to_string_lossy()))
}
