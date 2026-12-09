use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use super::super::filter::PickFilter;
use super::super::memory::Memory;
use super::super::naming;
use super::{Pick, absolute};
use crate::hub::Hub;
use crate::mailbox::{CmdError, Reply};
use crate::util::file_chooser::{AskingApp, Choice, PickArgs, PickMode};
use crate::util::{desktop, wire_path, xdg};

const ACTIVE_WINDOW_TOPIC: &str = "hypr.active";
const MNEMONIC: char = '_';
const NO_APP_NAME: &str = "An app";

fn default_accept(mode: PickMode) -> &'static str {
    match mode {
        PickMode::Open => "Open",
        PickMode::Save | PickMode::SaveMany => "Save",
        PickMode::Folder => "Select",
    }
}

fn fallback_folder(mode: PickMode) -> Option<PathBuf> {
    match mode {
        PickMode::Open => xdg::user_dir_named("DOWNLOAD"),
        PickMode::Save | PickMode::SaveMany => xdg::user_dir_named("DOCUMENTS"),
        PickMode::Folder => None,
    }
}

#[must_use]
fn without_mnemonics(label: &str) -> String {
    let mut plain = String::with_capacity(label.len());
    let mut characters = label.chars().peekable();
    while let Some(character) = characters.next() {
        if character != MNEMONIC {
            plain.push(character);
        } else if characters.next_if_eq(&MNEMONIC).is_some() {
            plain.push(MNEMONIC);
        }
    }
    plain
}

fn accept_label(args: &PickArgs) -> String {
    args.accept
        .as_deref()
        .map(without_mnemonics)
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| default_accept(args.mode).to_string())
}

pub(in super::super) async fn named(app: AskingApp, hub: &Hub) -> AskingApp {
    if !app.name.is_empty() {
        return app;
    }
    let active_class = || {
        let active = hub.get(ACTIVE_WINDOW_TOPIC)?;
        let class = active.get("class")?.as_str()?;
        (!class.is_empty()).then(|| class.to_string())
    };
    let Some(id) = app.id.filter(|id| !id.is_empty()).or_else(active_class) else {
        return AskingApp {
            name: NO_APP_NAME.into(),
            ..AskingApp::default()
        };
    };
    let looked_up = id.clone();
    let found = tokio::task::spawn_blocking(move || desktop::installed_apps().app_for(&looked_up))
        .await
        .ok()
        .flatten();
    match found {
        Some(found) => AskingApp {
            id: Some(id),
            name: found.display_name,
            icon: found.icon,
        },
        None => AskingApp {
            name: id.clone(),
            id: Some(id),
            icon: None,
        },
    }
}

pub(in super::super) struct Request {
    args: PickArgs,
    memory_key: String,
    filters: Vec<Arc<PickFilter>>,
}

fn check_names(args: &PickArgs) -> Result<(), CmdError> {
    if args.mode == PickMode::SaveMany && args.names.is_empty() {
        return Err(CmdError::bad_request("names: at least one name".into()));
    }
    if let Some((name, problem)) = args
        .names
        .iter()
        .find_map(|name| naming::problem(OsStr::new(name)).map(|problem| (name, problem)))
    {
        return Err(CmdError::bad_request(format!(
            "names: {name:?} has a problem: {}",
            problem.as_str()
        )));
    }
    Ok(())
}

pub(in super::super) fn request(mut args: PickArgs) -> Result<Request, CmdError> {
    check_names(&args)?;
    let filters = args
        .filters
        .iter()
        .map(|filter| Arc::new(PickFilter::from(filter)))
        .collect::<Vec<_>>();
    args.filter = args
        .filter
        .filter(|at| *at < filters.len())
        .or((!filters.is_empty()).then_some(0));
    args.folder = absolute(args.folder.take());
    args.file = absolute(args.file.take());
    let memory_key = match (&args.key, &args.app.id) {
        (Some(key), _) => format!("shell:{key}"),
        (None, id) => format!("app:{}", id.as_deref().unwrap_or_default()),
    };
    Ok(Request {
        args,
        memory_key,
        filters,
    })
}

impl Request {
    #[must_use]
    pub(in super::super) fn start_folders(&self, memory: &Memory) -> Vec<PathBuf> {
        self.args
            .file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .into_iter()
            .chain(self.args.folder.clone())
            .chain(
                memory
                    .app(&self.memory_key)
                    .and_then(|app| app.folder.clone()),
            )
            .chain(fallback_folder(self.args.mode))
            .collect()
    }

    #[must_use]
    pub(in super::super) fn prompt_row(&self, memory: &Memory, folder: &Path) -> Value {
        let args = &self.args;
        let remembered = memory.app(&self.memory_key);
        let name = args
            .file
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .or_else(|| args.name.clone());
        let filters: Vec<Value> = self
            .filters
            .iter()
            .map(|filter| json!({"name": filter.name}))
            .collect();
        json!({
            "mode": args.mode,
            "title": args.title.as_deref().unwrap_or(default_accept(args.mode)),
            "accept": accept_label(args),
            "multiple": args.multiple,
            "names": args.names,
            "app": {"name": args.app.name, "icon": args.app.icon},
            "filters": filters,
            "filter": args.filter,
            "choices": args.choices.iter().map(Choice::shown).collect::<Vec<Value>>(),
            "folder": wire_path::wire_path(folder),
            "name": name,
            "width": remembered.and_then(|app| app.width),
            "height": remembered.and_then(|app| app.height),
            "order": memory.order(),
            "hidden": memory.hidden_shown(),
        })
    }

    #[must_use]
    pub(super) fn into_pick(self, prompt: String, reply: Reply) -> Pick {
        Pick {
            prompt,
            token: self.args.pick,
            mode: self.args.mode,
            memory_key: self.memory_key,
            multiple: self.args.multiple,
            filter: self.args.filter,
            filters: self.filters,
            names: self.args.names,
            choices: self.args.choices,
            reply,
        }
    }
}
