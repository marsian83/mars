use std::collections::HashSet;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use super::super::super::files::trash::MountTable;
use super::super::answered::AnsweredScan;
use super::super::job::{
    ClashAnswer, JobId, JobKind, Problem, ProblemCode, Settled, SettledClash, SourcePrint,
};
use super::super::mounts;
use super::record::{Line, Record, appended_to, job_of, line_of, path_of, recorded};
use super::sweeping::parts_removed;

#[must_use]
pub(in super::super) fn earlier_run_swept(folder: &Path, id: JobId, kind: JobKind) -> Vec<Problem> {
    let path = path_of(folder, id, kind);
    if !path.exists() {
        return Vec::new();
    }
    let record = recorded(&path, &kind.to_string());
    let mut folders: Vec<PathBuf> = record.temp_folders.into_iter().map(PathBuf::from).collect();
    folders.extend(record.into.map(PathBuf::from));
    let mut problems = parts_removed(&folders, id.0);
    if let Some(target) = record.replacing.map(PathBuf::from) {
        let table = MountTable::read();
        if replace_settled(&table, &target) {
            let _named_again_if_unwritten = replace_dropped(&path);
        }
        problems.extend(replace_cut_off(&table, target));
    }
    problems
}

fn replace_settled(table: &MountTable, target: &Path) -> bool {
    mounts::stallable_top_in(table, target).is_none()
        && fs::symlink_metadata(target)
            .map_or_else(|error| error.kind() == io::ErrorKind::NotFound, |_| true)
}

fn replace_dropped(journal: &Path) -> io::Result<()> {
    let (mut file, _) = appended_to(journal)?;
    file.write_all(&line_of(&Line::Replaced)?)
}

#[derive(Debug)]
pub(in super::super) struct CutOff {
    pub id: JobId,
    pub kind: String,
    pub sources: Vec<PathBuf>,
    pub into: Option<PathBuf>,
    pub window: Option<String>,
    pub started: f64,
    pub finished: HashSet<PathBuf>,
    pub on_clash: Option<ClashAnswer>,
    pub answered: Vec<AnsweredScan>,
    pub settled_clashes: Vec<SettledClash>,
    pub partly_landed: Vec<Settled>,
    pub prints: Vec<SourcePrint>,
    pub problems: Vec<Problem>,
    pub parts_on_mounts: Vec<PathBuf>,
    pub journal: PathBuf,
}

#[must_use]
pub(in super::super) fn cut_off_jobs(folder: &Path) -> Vec<CutOff> {
    let Ok(found) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let table = MountTable::read();
    let mut cut = Vec::new();
    for entry in found.flatten() {
        let file = entry.path();
        let Some((id, kind)) = job_of(&file) else {
            fs::remove_file(&file).ok();
            continue;
        };
        let job = cleaned_up(id, recorded(&file, kind), &table, file);
        if job.parts_on_mounts.is_empty() {
            fs::remove_file(&job.journal).ok();
        }
        cut.push(job);
    }
    cut.sort_by_key(|cut| cut.id);
    cut
}

fn cleaned_up(id: JobId, record: Record, table: &MountTable, journal: PathBuf) -> CutOff {
    let sources: Vec<PathBuf> = record.sources.into_iter().map(PathBuf::from).collect();
    let finished: HashSet<PathBuf> = record.finished.into_iter().map(PathBuf::from).collect();
    let into = record.into.map(PathBuf::from);
    let mut folders: Vec<PathBuf> = record.temp_folders.into_iter().map(PathBuf::from).collect();
    folders.extend(into.clone());
    let (parts_on_mounts, folders): (Vec<PathBuf>, Vec<PathBuf>) = folders
        .into_iter()
        .partition(|folder| mounts::stallable_top_in(table, folder).is_some());
    let mut problems = parts_removed(&folders, id.0);
    if record.unreadable {
        problems.push(Problem {
            path: journal.clone(),
            code: ProblemCode::CutOff,
            msg: "Its own record was cut off too, so what else it had done is unknown".into(),
        });
    }
    problems.extend(
        sources
            .iter()
            .filter(|source| !finished.contains(*source))
            .map(|source| Problem {
                path: source.clone(),
                code: ProblemCode::CutOff,
                msg: "It was cut off when the shell stopped".into(),
            }),
    );
    problems.extend(
        record
            .replacing
            .map(PathBuf::from)
            .and_then(|target| replace_cut_off(table, target)),
    );
    CutOff {
        id,
        kind: record.kind,
        sources,
        into,
        window: record.window,
        started: record.started,
        finished,
        on_clash: record.on_clash,
        answered: record.answered,
        settled_clashes: record.settled_clashes,
        partly_landed: record.partly_landed,
        prints: record.prints,
        problems,
        parts_on_mounts,
        journal,
    }
}

fn replace_cut_off(table: &MountTable, target: PathBuf) -> Option<Problem> {
    let msg = if mounts::stallable_top_in(table, &target).is_some() {
        "The shell stopped while it was replacing this; if it is missing, the old one is in the Trash"
    } else if fs::symlink_metadata(&target)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        "The shell stopped while it was replacing this; the old one is in the Trash"
    } else {
        return None;
    };
    Some(Problem {
        path: target,
        code: ProblemCode::CutOff,
        msg: msg.into(),
    })
}
