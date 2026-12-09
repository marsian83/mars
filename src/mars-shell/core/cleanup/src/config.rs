use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TomlError};

use crate::file_name::{FileName, FileNameError};
use crate::limits::Limits;
use crate::relative_folder::{FolderError, RelativeFolder};
use crate::unused_file::UnusedFile;

const DEFAULTS_FILE: &str = "cleanup.toml";
const SETTINGS_FILE: &str = "mars/settings.toml";
const CACHE_JOBS: &str = "job";
const UNUSED_FILES: &str = "unused_file";
const NAME: &str = "name";
const FOLDER: &str = "folder";
const FILE: &str = "file";
const MARKER: &str = "marker";
const LOCK: &str = "lock";
const MAX_AGE_DAYS: &str = "max_age_days";
const UNUSED_FILE_KEYS: [&str; 6] = [NAME, FOLDER, FILE, MARKER, LOCK, MAX_AGE_DAYS];

pub(crate) struct Job {
    pub name: String,
    pub kind: JobKind,
}

pub(crate) enum JobKind {
    Cache(CacheJob),
    UnusedFile(UnusedFile),
}

pub(crate) struct CacheJob {
    pub folder: RelativeFolder,
    pub limits: Limits,
}

#[derive(Clone, Copy)]
enum Section {
    CacheJobs,
    UnusedFiles,
}

struct JobTable<'doc> {
    section: Section,
    table: &'doc Table,
}

#[derive(Default)]
pub(crate) struct Config {
    pub jobs: Vec<Job>,
    pub rejected: Vec<JobError>,
    pub unmatched_overrides: Vec<String>,
}

#[derive(Debug, Error)]
pub(crate) enum ConfigError {
    #[error("{} is missing", path.display())]
    Missing { path: PathBuf },
    #[error("{}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
    #[error("{}: only [[job]] and [[unused_file]] tables belong here", path.display())]
    NotJobs { path: PathBuf },
    #[error("{}: cleanup must hold [cleanup.<name>] tables", path.display())]
    NotOverrides { path: PathBuf },
}

#[derive(Debug, Error)]
#[error("{}, job {job}: {problem}", file.display())]
pub(crate) struct JobError {
    file: PathBuf,
    job: String,
    problem: Problem,
}

#[derive(Debug, Error)]
enum Problem {
    #[error("{0} is missing")]
    Missing(String),
    #[error("{0} isn't text")]
    NotText(String),
    #[error("name must be lowercase letters, digits and -")]
    BadName,
    #[error("another job has this name")]
    DuplicateName,
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error("{key} {source}")]
    FileName { key: String, source: FileNameError },
    #[error("{first} and {second} name the same file")]
    SameFile {
        first: &'static str,
        second: &'static str,
    },
    #[error("unknown key {0}")]
    UnknownKey(String),
    #[error("{0} must be a whole number above 0")]
    NotPositive(String),
    #[error("no limit is set: max_megabytes, max_files or max_age_days")]
    NoLimit,
    #[error("the override isn't a table")]
    OverrideNotATable,
}

pub(crate) fn read(share_dir: &Path, config_dir: &Path) -> Result<Config, ConfigError> {
    let defaults_path = share_dir.join(DEFAULTS_FILE);
    let settings_path = config_dir.join(SETTINGS_FILE);
    let defaults = read_document(&defaults_path)?.ok_or_else(|| ConfigError::Missing {
        path: defaults_path.clone(),
    })?;
    let settings = read_document(&settings_path)?.unwrap_or_default();
    let tables = job_tables(&defaults).ok_or_else(|| ConfigError::NotJobs {
        path: defaults_path.clone(),
    })?;
    let mut overrides = override_items(&settings).ok_or_else(|| ConfigError::NotOverrides {
        path: settings_path.clone(),
    })?;
    let mut names = BTreeSet::new();
    let mut config = Config::default();
    for (position, JobTable { section, table }) in tables.into_iter().enumerate() {
        let name = table.get(NAME).and_then(Item::as_str);
        let override_item = name.and_then(|name| overrides.remove(name));
        let rejected = |file: &Path, problem: Problem| JobError {
            file: file.to_path_buf(),
            job: name.map_or_else(|| format!("#{}", position + 1), str::to_string),
            problem,
        };
        if name.is_some_and(|name| !names.insert(name)) {
            config
                .rejected
                .push(rejected(&defaults_path, Problem::DuplicateName));
            continue;
        }
        let mut job = match job_from(section, table) {
            Ok(job) => job,
            Err(problem) => {
                config.rejected.push(rejected(&defaults_path, problem));
                continue;
            }
        };
        if let Some(item) = override_item
            && let Err(problem) = apply_override(&mut job.kind, item)
        {
            config.rejected.push(rejected(&settings_path, problem));
            continue;
        }
        config.jobs.push(job);
    }
    config.unmatched_overrides = overrides.into_keys().map(str::to_string).collect();
    Ok(config)
}

fn read_document(path: &Path) -> Result<Option<DocumentMut>, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Unreadable {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let document: DocumentMut = text.parse().map_err(|source| ConfigError::Broken {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(Some(document))
}

fn job_tables(document: &DocumentMut) -> Option<Vec<JobTable<'_>>> {
    let mut tables = Vec::new();
    for (key, item) in document.iter() {
        let section = match key {
            CACHE_JOBS => Section::CacheJobs,
            UNUSED_FILES => Section::UnusedFiles,
            _ => return None,
        };
        let section_tables = item.as_array_of_tables()?.iter();
        tables.extend(section_tables.map(|table| JobTable { section, table }));
    }
    Some(tables)
}

fn override_items(document: &DocumentMut) -> Option<BTreeMap<&str, &Item>> {
    let Some(item) = document.get("cleanup") else {
        return Some(BTreeMap::new());
    };
    Some(item.as_table_like()?.iter().collect())
}

fn job_from(section: Section, table: &Table) -> Result<Job, Problem> {
    let name = text_in(table, NAME)?;
    let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    if name.is_empty() || !name.bytes().all(allowed) {
        return Err(Problem::BadName);
    }
    let kind = match section {
        Section::CacheJobs => JobKind::Cache(cache_job_from(table)?),
        Section::UnusedFiles => JobKind::UnusedFile(unused_file_from(table)?),
    };
    Ok(Job {
        name: name.to_string(),
        kind,
    })
}

fn cache_job_from(table: &Table) -> Result<CacheJob, Problem> {
    let folder: RelativeFolder = text_in(table, FOLDER)?.parse()?;
    let mut limits = Limits::default();
    for (key, item) in table {
        if key != NAME && key != FOLDER {
            set_limit(&mut limits, key, item)?;
        }
    }
    if limits == Limits::default() {
        return Err(Problem::NoLimit);
    }
    Ok(CacheJob { folder, limits })
}

fn unused_file_from(table: &Table) -> Result<UnusedFile, Problem> {
    if let Some((key, _)) = table
        .iter()
        .find(|(key, _)| !UNUSED_FILE_KEYS.contains(key))
    {
        return Err(Problem::UnknownKey(key.to_string()));
    }
    let max_age_days = table
        .get(MAX_AGE_DAYS)
        .ok_or_else(|| Problem::Missing(MAX_AGE_DAYS.to_string()))?;
    let file = file_name_in(table, FILE)?;
    let marker = file_name_in(table, MARKER)?;
    let lock = match table.get(LOCK) {
        Some(_) => Some(file_name_in(table, LOCK)?),
        None => None,
    };
    let mut named = vec![(FILE, &file), (MARKER, &marker)];
    named.extend(lock.as_ref().map(|lock| (LOCK, lock)));
    all_different(&named)?;
    Ok(UnusedFile {
        folder: text_in(table, FOLDER)?.parse()?,
        file,
        marker,
        lock,
        max_age_days: positive_number(MAX_AGE_DAYS, max_age_days)?,
    })
}

fn file_name_in(table: &Table, key: &str) -> Result<FileName, Problem> {
    text_in(table, key)?
        .parse()
        .map_err(|source| Problem::FileName {
            key: key.to_string(),
            source,
        })
}

fn all_different(named: &[(&'static str, &FileName)]) -> Result<(), Problem> {
    for (index, &(first, name)) in named.iter().enumerate() {
        let later = &named[index + 1..];
        if let Some(&(second, _)) = later.iter().find(|&&(_, other)| other == name) {
            return Err(Problem::SameFile { first, second });
        }
    }
    Ok(())
}

fn apply_override(kind: &mut JobKind, item: &Item) -> Result<(), Problem> {
    let table = item.as_table_like().ok_or(Problem::OverrideNotATable)?;
    for (key, item) in table.iter() {
        match kind {
            JobKind::Cache(job) => set_limit(&mut job.limits, key, item)?,
            JobKind::UnusedFile(file) if key == MAX_AGE_DAYS => {
                file.max_age_days = positive_number(key, item)?;
            }
            JobKind::UnusedFile(_) => return Err(Problem::UnknownKey(key.to_string())),
        }
    }
    Ok(())
}

fn text_in<'table>(table: &'table Table, key: &str) -> Result<&'table str, Problem> {
    let item = table
        .get(key)
        .ok_or_else(|| Problem::Missing(key.to_string()))?;
    item.as_str()
        .ok_or_else(|| Problem::NotText(key.to_string()))
}

fn set_limit(limits: &mut Limits, key: &str, item: &Item) -> Result<(), Problem> {
    let limit = match key {
        "max_megabytes" => &mut limits.megabytes,
        "max_files" => &mut limits.files,
        MAX_AGE_DAYS => &mut limits.age_days,
        _ => return Err(Problem::UnknownKey(key.to_string())),
    };
    *limit = Some(positive_number(key, item)?);
    Ok(())
}

fn positive_number(key: &str, item: &Item) -> Result<NonZeroU64, Problem> {
    item.as_integer()
        .and_then(|integer| u64::try_from(integer).ok())
        .and_then(NonZeroU64::new)
        .ok_or_else(|| Problem::NotPositive(key.to_string()))
}
