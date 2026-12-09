use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use super::super::filter::PickFilter;
use super::super::mime::MimeDb;
use super::super::naming;
use crate::mailbox::CmdError;
use crate::util::file_chooser::PickMode;
use crate::util::wire_path;

pub(in super::super) struct Asked {
    pub(super) rules: Rules,
    pub(super) chosen: Vec<PathBuf>,
    pub(super) name: Option<String>,
    pub filter: Option<usize>,
    pub(super) replace: bool,
}

impl Asked {
    pub(in super::super) fn paths(&self, mime: &MimeDb) -> Result<Vec<PathBuf>, CmdError> {
        let chosen = Chosen {
            paths: &self.chosen,
            name: self.name.as_deref(),
        };
        self.rules
            .answered_paths(chosen, self.filter, self.replace, mime)
    }
}

struct Chosen<'a> {
    paths: &'a [PathBuf],
    name: Option<&'a str>,
}

pub(super) struct Rules {
    pub(super) mode: PickMode,
    pub(super) multiple: bool,
    pub(super) filters: Vec<Arc<PickFilter>>,
    pub(super) names: Vec<String>,
}

impl Rules {
    fn answered_paths(
        &self,
        Chosen {
            paths: chosen,
            name,
        }: Chosen<'_>,
        filter: Option<usize>,
        replace: bool,
        mime: &MimeDb,
    ) -> Result<Vec<PathBuf>, CmdError> {
        if chosen.is_empty() || chosen.iter().any(|path| !path.is_absolute()) {
            return Err(CmdError::bad_request("paths: absolute paths".into()));
        }
        if chosen.len() > 1 && !(self.mode == PickMode::Open && self.multiple) {
            return Err(CmdError::new(
                "one_only",
                "only one path can be chosen here".into(),
            ));
        }
        match self.mode {
            PickMode::Open => {
                for path in chosen {
                    self.check_openable(path, filter, mime)?;
                }
                Ok(chosen.to_vec())
            }
            PickMode::Folder => {
                if !chosen[0].is_dir() {
                    return Err(refused_path("not_folder", "is not a folder", &chosen[0]));
                }
                Ok(chosen.to_vec())
            }
            PickMode::Save => {
                let name = typed_name(name)?;
                writable_folder(&chosen[0])?;
                let paths = vec![chosen[0].join(name)];
                check_overwrite(&paths, replace)?;
                Ok(paths)
            }
            PickMode::SaveMany => {
                writable_folder(&chosen[0])?;
                let paths: Vec<PathBuf> =
                    self.names.iter().map(|name| chosen[0].join(name)).collect();
                check_overwrite(&paths, replace)?;
                Ok(paths)
            }
        }
    }

    fn check_openable(
        &self,
        path: &Path,
        filter: Option<usize>,
        mime: &MimeDb,
    ) -> Result<(), CmdError> {
        let Ok(metadata) = path.metadata() else {
            return Err(refused_path("missing", "doesn't exist", path));
        };
        if metadata.is_dir() {
            return Err(refused_path("is_folder", "is a folder", path));
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let fits = filter
            .and_then(|at| self.filters.get(at))
            .is_none_or(|filter| filter.takes(&name, mime.by_name(&name), mime));
        if !fits {
            return Err(refused_path("filtered", "doesn't match the filter", path));
        }
        Ok(())
    }
}

fn typed_name(name: Option<&str>) -> Result<&str, CmdError> {
    let name = name.ok_or_else(|| CmdError::bad_request("name: the typed name".into()))?;
    match naming::problem(OsStr::new(name)) {
        Some(problem) => Err(CmdError::new(
            "name_problem",
            format!("the name has a problem: {}", problem.as_str()),
        )
        .with_detail(json!({"problem": problem.as_str()}))),
        None => Ok(name),
    }
}

fn refused_path(code: &'static str, why: &str, path: &Path) -> CmdError {
    CmdError::new(code, format!("{} {why}", path.display()))
        .with_detail(json!({"path": wire_path::wire_path(path)}))
}

fn shown_names<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Vec<String> {
    paths
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

fn check_overwrite(paths: &[PathBuf], replace: bool) -> Result<(), CmdError> {
    let folders = shown_names(paths.iter().filter(|path| path.is_dir()));
    if !folders.is_empty() {
        return Err(CmdError::new(
            "folder_clash",
            format!("{} would replace a folder", folders.join(", ")),
        )
        .with_detail(json!({"names": folders})));
    }
    let clashes = shown_names(paths.iter().filter(|path| path.symlink_metadata().is_ok()));
    if replace || clashes.is_empty() {
        return Ok(());
    }
    Err(CmdError::new(
        "exists",
        format!(
            "{} already exists and the answer didn't say replace",
            clashes.join(", ")
        ),
    )
    .with_detail(json!({"names": clashes})))
}

fn writable_folder(folder: &Path) -> Result<(), CmdError> {
    if naming::folder_takes_files(folder) {
        Ok(())
    } else {
        Err(refused_path("read_only", "can't be written to", folder))
    }
}
