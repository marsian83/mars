use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Value, json};

use super::commands::Read;
use super::offer::{Offer, offer_for};
use crate::args;
use crate::mailbox::CmdError;
use crate::modules::files::mime;
use crate::modules::files::mime::MimeDb;

const PHONE_SCHEME: &str = "phone://";
pub(super) const NO_APP: &str = "no_app";

#[derive(Debug, PartialEq)]
pub(super) struct Launch {
    pub app: String,
    pub paths: Vec<String>,
}

#[derive(Debug)]
pub(super) struct OpenRequest {
    pub paths: Vec<String>,
    pub app: Option<String>,
    pub remember: bool,
    pub offer: bool,
}

impl OpenRequest {
    pub(super) fn parse(request: &Value) -> Result<OpenRequest, CmdError> {
        let wrong = || CmdError::bad_request("paths: a list of absolute paths".into());
        let listed = request
            .get("paths")
            .and_then(Value::as_array)
            .filter(|listed| !listed.is_empty())
            .ok_or_else(wrong)?;
        let mut paths = Vec::new();
        for path in listed {
            let path = path.as_str().ok_or_else(wrong)?;
            if path.starts_with(PHONE_SCHEME) {
                return Err(CmdError::bad_request(format!(
                    "{path}: phone files open once fetched"
                )));
            }
            if !path.starts_with('/') {
                return Err(wrong());
            }
            paths.push(path.to_string());
        }
        let app = args::optional_text(request, "app")?.map(String::from);
        let remember = match request.get("remember") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(remember)) => *remember,
            Some(_) => return Err(CmdError::bad_request("remember: true or false".into())),
        };
        if remember && app.is_none() {
            return Err(CmdError::bad_request("remember: only with app".into()));
        }
        let offer = match request.get("without_offer") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(without)) => !*without,
            Some(_) => return Err(CmdError::bad_request("without_offer: true or false".into())),
        };
        Ok(OpenRequest {
            paths,
            app,
            remember,
            offer,
        })
    }
}

pub(super) fn launches(read: &Read, request: OpenRequest) -> Result<Vec<Launch>, CmdError> {
    let typed = typed(read, &request.paths)?;
    if let Some(app) = request.app {
        read.app_opening_files(&app)?;
        if request.remember {
            let mut mimes: Vec<String> = Vec::new();
            for (_, mime) in &typed {
                let mime = read.types.canonical(mime).to_string();
                if !mimes.contains(&mime) {
                    mimes.push(mime);
                }
            }
            read.remember(&app, &mimes)?;
        }
        let paths = typed.into_iter().map(|(path, _)| path).collect();
        return Ok(vec![Launch { app, paths }]);
    }
    let sorted = by_default_app(read, typed);
    if sorted.all_open() {
        Ok(sorted.launches)
    } else {
        Err(sorted.no_app())
    }
}

#[derive(Debug)]
pub(super) struct Sorted {
    pub launches: Vec<Launch>,
    without_app: Vec<(String, String)>,
}

impl Sorted {
    #[must_use]
    pub(super) fn no_app(&self) -> CmdError {
        let mut mimes: Vec<&str> = Vec::new();
        for (_, mime) in &self.without_app {
            if !mimes.contains(&mime.as_str()) {
                mimes.push(mime);
            }
        }
        let message = format!("no app opens {}", mimes.join(", "));
        CmdError::new(NO_APP, message).with_detail(json!({"mimes": mimes}))
    }

    #[must_use]
    pub(super) fn all_open(&self) -> bool {
        self.without_app.is_empty()
    }

    #[must_use]
    pub(super) fn offer(&self, types: &MimeDb) -> Option<Offer> {
        let mut offers = self
            .without_app
            .iter()
            .map(|(path, mime)| offer_for(types, path, mime))
            .collect::<Option<Vec<Offer>>>()?
            .into_iter();
        let mut first = offers.next()?;
        for offer in offers {
            if offer.app == first.app {
                first.files.extend(offer.files);
            }
        }
        Some(first)
    }
}

pub(super) fn sorted(read: &Read, paths: &[String]) -> Result<Sorted, CmdError> {
    Ok(by_default_app(read, typed(read, paths)?))
}

fn typed(read: &Read, paths: &[String]) -> Result<Vec<(String, String)>, CmdError> {
    paths
        .iter()
        .map(|path| Ok((path.clone(), type_of(&read.types, path)?.to_string())))
        .collect()
}

fn by_default_app(read: &Read, typed: Vec<(String, String)>) -> Sorted {
    let mut defaults: HashMap<String, (String, Option<String>)> = HashMap::new();
    let mut launches: Vec<Launch> = Vec::new();
    let mut without_app: Vec<(String, String)> = Vec::new();
    for (path, mime) in typed {
        let (opened_as, default) = defaults
            .entry(mime)
            .or_insert_with_key(|mime| {
                let (opened_as, choices) = read.opening_choices(mime);
                (opened_as, choices.default)
            })
            .clone();
        let Some(app) = default else {
            without_app.push((path, opened_as));
            continue;
        };
        match launches.iter_mut().find(|launch| launch.app == app) {
            Some(launch) => launch.paths.push(path),
            None => launches.push(Launch {
                app,
                paths: vec![path],
            }),
        }
    }
    Sorted {
        launches,
        without_app,
    }
}

pub(super) fn type_of<'db>(types: &'db MimeDb, path: &str) -> Result<&'db str, CmdError> {
    let metadata = fs::metadata(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => CmdError::not_found(format!("{path}: not found")),
        _ => CmdError::new("failed", format!("{path}: {error}")),
    })?;
    if metadata.is_dir() {
        return Ok(mime::FOLDER);
    }
    let name = Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    Ok(types.by_name(&name))
}
