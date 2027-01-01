use std::collections::HashMap;
use std::collections::HashSet;
use std::io;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use mars_store_catalog::stripped_name;
use thiserror::Error;

use super::builds::BuildHistory;
use super::offer::CuratedLinks;
use super::pinned::PinError;
use super::pinned::Pinned;
use super::pinned::ScriptFile;
use super::rpc;
use super::rpc::AurRecord;
use super::rpc::RpcError;
use super::rpc::UNREACHED;

const KEPT_LOOKUPS: usize = 64;
const FOUND_FRESH_FOR: Duration = Duration::from_mins(10);
const FAILED_FRESH_FOR: Duration = Duration::from_secs(30);
const MOST_VARIANTS: usize = 40;

pub(crate) struct AurFound {
    pub(crate) records: Vec<AurRecord>,
    pub(crate) curated: CuratedLinks,
    pub(crate) history: BuildHistory,
}

#[cfg(test)]
impl AurFound {
    pub(crate) fn of(records: Vec<AurRecord>) -> AurFound {
        AurFound {
            records,
            curated: CuratedLinks::default(),
            history: BuildHistory::default(),
        }
    }
}

pub(crate) enum Lookup<'a> {
    Loading,
    Failed,
    Done(&'a AurFound),
}

pub(crate) struct Script {
    pub(crate) commit: String,
    pub(crate) files: Vec<ScriptFile>,
}

#[derive(Debug, Error)]
pub(crate) enum ScriptError {
    #[error(transparent)]
    Rpc(#[from] RpcError),
    #[error("{0} is not in the AUR")]
    NotInAur(String),
    #[error(transparent)]
    Pin(#[from] PinError),
    #[error("reading the build script: {0}")]
    Read(#[from] io::Error),
}

pub(crate) enum Landed {
    Lookup {
        package: String,
        found: Option<AurFound>,
    },
    Script {
        call: u64,
        script: Result<Script, ScriptError>,
    },
}

enum Ask {
    Lookup(String),
    Script { call: u64, package: String },
}

pub(crate) struct AurLookups {
    asks: Sender<Ask>,
    kept: HashMap<String, Kept>,
    asked: HashSet<String>,
}

struct Kept {
    at: Instant,
    found: Option<AurFound>,
}

impl AurLookups {
    pub(crate) fn started(landed: impl Fn(Landed) + Send + 'static) -> AurLookups {
        let (asks, asked) = mpsc::channel();
        thread::Builder::new()
            .name("aur".to_string())
            .spawn(move || answer_until_dropped(&asked, &landed))
            .expect("the process can start one AUR thread");
        AurLookups {
            asks,
            kept: HashMap::new(),
            asked: HashSet::new(),
        }
    }

    #[must_use]
    pub(crate) fn lookup(&self, package: &str) -> Lookup<'_> {
        match self.kept.get(package) {
            None => Lookup::Loading,
            Some(Kept { found: None, .. }) => Lookup::Failed,
            Some(Kept {
                found: Some(found), ..
            }) => Lookup::Done(found),
        }
    }

    pub(crate) fn want(&mut self, package: &str) {
        let fresh = self.kept.get(package).is_some_and(|kept| {
            let fresh_for = match kept.found {
                Some(_) => FOUND_FRESH_FOR,
                None => FAILED_FRESH_FOR,
            };
            kept.at.elapsed() < fresh_for
        });
        if fresh || !self.asked.insert(package.to_string()) {
            return;
        }
        self.ask(Ask::Lookup(package.to_string()));
    }

    pub(crate) fn forget_failed(&mut self) {
        self.kept.retain(|_, kept| kept.found.is_some());
    }

    pub(crate) fn want_script(&self, call: u64, package: &str) {
        self.ask(Ask::Script {
            call,
            package: package.to_string(),
        });
    }

    pub(crate) fn landed(&mut self, package: String, found: Option<AurFound>) {
        self.asked.remove(&package);
        if self.kept.len() >= KEPT_LOOKUPS && !self.kept.contains_key(&package) {
            let oldest = self
                .kept
                .iter()
                .min_by_key(|(_, kept)| kept.at)
                .map(|(name, _)| name.clone());
            if let Some(oldest) = oldest {
                self.kept.remove(&oldest);
            }
        }
        let at = Instant::now();
        self.kept.insert(package, Kept { at, found });
    }

    fn ask(&self, ask: Ask) {
        self.asks
            .send(ask)
            .expect("the AUR thread runs until its AurLookups drops");
    }
}

fn answer_until_dropped(asked: &Receiver<Ask>, landed: &impl Fn(Landed)) {
    while let Ok(ask) = asked.recv() {
        match ask {
            Ask::Lookup(package) => {
                let found = looked_up(&package)
                    .inspect_err(|error| log::info!("looking up {package} in the AUR: {error}"))
                    .ok();
                landed(Landed::Lookup { package, found });
            }
            Ask::Script { call, package } => landed(Landed::Script {
                call,
                script: script_of(&package),
            }),
        }
    }
}

fn looked_up(package: &str) -> Result<AurFound, RpcError> {
    let mut names = match rpc::providers(&stripped_name(package)) {
        Ok(names) => names,
        Err(RpcError::Refused(said)) => {
            log::info!("the AUR lists no variants of {package}: {said}");
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    names.truncate(MOST_VARIANTS);
    if !names.iter().any(|name| name == package) {
        names.push(package.to_string());
    }
    let asked: Vec<&str> = names.iter().map(String::as_str).collect();
    Ok(AurFound {
        records: rpc::info(&asked)?,
        curated: CuratedLinks::read(),
        history: BuildHistory::read(),
    })
}

fn script_of(package: &str) -> Result<Script, ScriptError> {
    let records = rpc::info(&[package])?;
    let record = records
        .first()
        .ok_or_else(|| ScriptError::NotInAur(package.to_string()))?;
    let pinned = Pinned::fetched(&record.base)?;
    Ok(Script {
        files: pinned.script()?,
        commit: pinned.commit,
    })
}

impl ScriptError {
    #[must_use]
    pub(crate) fn message(&self) -> String {
        match self {
            ScriptError::Rpc(RpcError::Offline(_)) => UNREACHED.to_string(),
            ScriptError::Pin(PinError::NoGit) => PinError::NoGit.to_string(),
            other => format!("Couldn't fetch the build script: {other}"),
        }
    }

    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            ScriptError::Rpc(RpcError::Offline(_)) => "unreachable",
            ScriptError::NotInAur(_) => "not_found",
            ScriptError::Pin(PinError::BadName(_)) => "bad_request",
            ScriptError::Pin(PinError::Clone { .. }) => "download_failed",
            ScriptError::Rpc(_) | ScriptError::Pin(_) | ScriptError::Read(_) => "failed",
        }
    }
}
