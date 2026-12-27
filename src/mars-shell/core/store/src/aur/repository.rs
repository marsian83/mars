use std::collections::BTreeMap;
use std::env;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::thread;

use thiserror::Error;

use super::pinned::BUILD_SCRIPT;
use super::pinned::GIT;
use super::pinned::GIT_FOLDER;
use super::pinned::GIT_SETTINGS;
use super::pinned::MOST_FILE_BYTES;
use super::pinned::SOURCE_INFO;

const CUT_SHORT: &[u8] = b"true";
const COMPLETE: &[u8] = b"false";
const MISSING_SUFFIX: &str = " missing";
const HUNK_START: &str = "@@";
const READ_ALONE: [(&str, &str); 6] = [
    ("LC_ALL", "C"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_ATTR_NOSYSTEM", "1"),
    ("GIT_NO_REPLACE_OBJECTS", "1"),
    ("GIT_TERMINAL_PROMPT", "0"),
];
const PLAIN_DIFF: [&str; 8] = [
    "diff",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-renames",
    "--text",
    "--unified=3",
    "--default-prefix",
];

pub(super) struct Repository {
    git_folder: PathBuf,
}

#[derive(Debug, Error)]
pub(crate) enum RepositoryError {
    #[error("running git: {0}")]
    Start(#[source] io::Error),
    #[error("git {asked}: {said}")]
    Failed { asked: String, said: String },
    #[error("reading what git answered: {0}")]
    Read(#[from] io::Error),
    #[error("git's answer to {0} can't be read")]
    Unreadable(&'static str),
    #[error("{0} is missing or too large to read")]
    NoText(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TreeEntry {
    pub(super) mode: String,
    pub(super) object: String,
}

pub(super) type Tree = BTreeMap<Vec<u8>, TreeEntry>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Blob {
    Missing,
    TooLarge(u64),
    Content(Vec<u8>),
}

pub(super) struct CommitScripts<'a> {
    pub(super) commit: &'a str,
    pub(super) source_info: Blob,
    pub(super) build_script: Blob,
}

impl Repository {
    pub(super) fn at(folder: &Path) -> Repository {
        Repository {
            git_folder: folder.join(GIT_FOLDER),
        }
    }

    pub(super) fn head(&self) -> Result<String, RepositoryError> {
        let answer = self.answer(&["rev-parse", "--verify", "HEAD"])?;
        Ok(String::from_utf8_lossy(&answer).trim().to_string())
    }

    pub(super) fn is_cut_short(&self) -> Result<bool, RepositoryError> {
        let answer = self.answer(&["rev-parse", "--is-shallow-repository"])?;
        match answer.trim_ascii() {
            CUT_SHORT => Ok(true),
            COMPLETE => Ok(false),
            _ => Err(RepositoryError::Unreadable("rev-parse")),
        }
    }

    pub(super) fn commits_oldest_first(&self, tip: &str) -> Result<Vec<String>, RepositoryError> {
        let answer = self.answer(&["rev-list", "--topo-order", "--reverse", tip])?;
        Ok(String::from_utf8_lossy(&answer)
            .lines()
            .map(String::from)
            .collect())
    }

    pub(super) fn tree(&self, commit: &str) -> Result<Tree, RepositoryError> {
        let answer = self.answer(&["ls-tree", "-r", "-z", "--full-tree", commit])?;
        let mut tree = Tree::new();
        for listed in answer.split(|&byte| byte == 0) {
            if listed.is_empty() {
                continue;
            }
            let (name, entry) = tree_entry(listed).ok_or(RepositoryError::Unreadable("ls-tree"))?;
            if tree.insert(name, entry).is_some() {
                return Err(RepositoryError::Unreadable("ls-tree"));
            }
        }
        Ok(tree)
    }

    pub(super) fn source_info(&self, commit: &str) -> Result<String, RepositoryError> {
        let asked = format!("{commit}:{SOURCE_INFO}");
        match self.blob(&asked)? {
            Blob::Content(content) => Ok(String::from_utf8_lossy(&content).into_owned()),
            Blob::Missing | Blob::TooLarge(_) => Err(RepositoryError::NoText(asked)),
        }
    }

    pub(super) fn blob(&self, object: &str) -> Result<Blob, RepositoryError> {
        self.with_blobs(format!("{object}\n"), |output| Ok(next_blob(output)?))
    }

    pub(super) fn visit_scripts(
        &self,
        commits: &[String],
        mut visit: impl FnMut(CommitScripts<'_>) -> Result<(), RepositoryError>,
    ) -> Result<(), RepositoryError> {
        let asked: Vec<String> = commits
            .iter()
            .map(|commit| format!("{commit}:{SOURCE_INFO}\n{commit}:{BUILD_SCRIPT}\n"))
            .collect();
        self.with_blobs(asked.concat(), |output| {
            for commit in commits {
                visit(CommitScripts {
                    commit,
                    source_info: next_blob(output)?,
                    build_script: next_blob(output)?,
                })?;
            }
            Ok(())
        })
    }

    pub(super) fn diff_lines(&self, old: &str, new: &str) -> Result<Vec<u8>, RepositoryError> {
        let mut asked = PLAIN_DIFF.to_vec();
        asked.extend([old, new, "--"]);
        let answer = self.answer(&asked)?;
        let headers: usize = answer
            .split_inclusive(|&byte| byte == b'\n')
            .take_while(|line| !line.starts_with(HUNK_START.as_bytes()))
            .map(<[u8]>::len)
            .sum();
        Ok(answer[headers..].to_vec())
    }

    fn with_blobs<T>(
        &self,
        asked: String,
        read: impl FnOnce(&mut dyn BufRead) -> Result<T, RepositoryError>,
    ) -> Result<T, RepositoryError> {
        let mut child = self
            .command()
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(RepositoryError::Start)?;
        let mut questions = child.stdin.take().expect("git was started with a pipe");
        let answers = child.stdout.take().expect("git was started with a pipe");
        let blobs = thread::scope(|scope| {
            scope.spawn(move || questions.write_all(asked.as_bytes()));
            read(&mut BufReader::new(answers))
        });
        child.wait()?;
        blobs
    }

    fn answer(&self, asked: &[&str]) -> Result<Vec<u8>, RepositoryError> {
        let output = self
            .command()
            .args(asked)
            .stdin(Stdio::null())
            .output()
            .map_err(RepositoryError::Start)?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(RepositoryError::Failed {
            asked: asked.join(" "),
            said: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }

    pub(super) fn piped(&self) -> Command {
        let mut git = self.command();
        git.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        mars_fetch::stop_with_core(&mut git);
        git
    }

    fn command(&self) -> Command {
        let mut command = Command::new(GIT);
        command
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .envs(READ_ALONE)
            .env("GIT_NO_LAZY_FETCH", "1")
            .args(GIT_SETTINGS)
            .arg("--git-dir")
            .arg(&self.git_folder);
        command
    }
}

fn tree_entry(listed: &[u8]) -> Option<(Vec<u8>, TreeEntry)> {
    let tab = listed.iter().position(|&byte| byte == b'\t')?;
    let (about, name) = (str::from_utf8(&listed[..tab]).ok()?, &listed[tab + 1..]);
    let mut fields = about.split(' ');
    let (mode, _kind, object) = (fields.next()?, fields.next()?, fields.next()?);
    let entry = TreeEntry {
        mode: mode.to_string(),
        object: object.to_string(),
    };
    Some((name.to_vec(), entry))
}

fn next_blob(output: &mut dyn BufRead) -> io::Result<Blob> {
    let mut header = String::new();
    output.read_line(&mut header)?;
    let header = header.trim_end();
    if header.ends_with(MISSING_SUFFIX) {
        return Ok(Blob::Missing);
    }
    let size: u64 = header
        .rsplit(' ')
        .next()
        .and_then(|size| size.parse().ok())
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut content = Vec::new();
    let mut object = Read::take(&mut *output, size);
    let read = if size > MOST_FILE_BYTES {
        io::copy(&mut object, &mut io::sink())?
    } else {
        u64::try_from(object.read_to_end(&mut content)?).unwrap_or(u64::MAX)
    };
    let mut line_end = [0];
    output.read_exact(&mut line_end)?;
    if read != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if size > MOST_FILE_BYTES {
        Ok(Blob::TooLarge(size))
    } else {
        Ok(Blob::Content(content))
    }
}
