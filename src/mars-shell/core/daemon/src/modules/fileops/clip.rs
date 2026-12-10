use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::super::drives::uri_path;
use super::super::files::commands::entries;
use super::extracting;
use super::mounts::FILE_SYSTEM_LIMIT;
use crate::mailbox::CmdError;
use crate::util::file_uri;

const COPIED_FILES: &str = "x-special/gnome-copied-files";
const URI_LIST: &str = "text/uri-list";
const CUT_SELECTION: &str = "application/x-kde-cutselection";
const PLAIN_TEXT_UTF8: &str = "text/plain;charset=utf-8";
const PLAIN_TEXT: &str = "text/plain";
pub(in crate::modules) const CLIPBOARD_TYPES: [&str; 5] = [
    COPIED_FILES,
    URI_LIST,
    CUT_SELECTION,
    PLAIN_TEXT_UTF8,
    PLAIN_TEXT,
];
const CUT_MARK: &str = "1";
const URI_LIST_COMMENT: char = '#';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesture {
    Copy,
    Cut,
}

impl Gesture {
    fn word(self) -> &'static str {
        match self {
            Gesture::Copy => "copy",
            Gesture::Cut => "cut",
        }
    }

    fn from_word(word: &str) -> Option<Gesture> {
        match word {
            "copy" => Some(Gesture::Copy),
            "cut" => Some(Gesture::Cut),
            _ => None,
        }
    }
}

struct Clipped {
    items: Vec<String>,
    gesture: Gesture,
}

pub(super) async fn offer(args: Value) -> Result<Value, CmdError> {
    let paths = entries(&args, "paths")?;
    if paths.is_empty() {
        return Err(CmdError::bad_request("paths: at least one".into()));
    }
    let gesture = gesture(&args)?;
    let checking = paths.clone();
    let looked = tokio::task::spawn_blocking(move || {
        checking
            .iter()
            .any(|path| extracting::is_inside_an_archive(path))
    });
    let packed = matches!(
        tokio::time::timeout(FILE_SYSTEM_LIMIT, looked).await,
        Ok(Ok(true))
    );
    if packed {
        return Ok(json!({"types": {PLAIN_TEXT_UTF8: plain_lines(&paths)}}));
    }
    Ok(json!({"types": offered_types(&paths, gesture)}))
}

fn plain_lines(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n")
}

fn gesture(args: &Value) -> Result<Gesture, CmdError> {
    match args.get("cut") {
        None | Some(Value::Null | Value::Bool(false)) => Ok(Gesture::Copy),
        Some(Value::Bool(true)) => Ok(Gesture::Cut),
        Some(_) => Err(CmdError::bad_request("cut: true or false".into())),
    }
}

fn offered_types(paths: &[PathBuf], gesture: Gesture) -> Map<String, Value> {
    let uris: Vec<String> = paths
        .iter()
        .map(|path| file_uri::uri_of_path(path))
        .collect();
    let mut types = Map::new();
    types.insert(
        COPIED_FILES.into(),
        format!("{}\n{}", gesture.word(), uris.join("\n")).into(),
    );
    types.insert(URI_LIST.into(), format!("{}\r\n", uris.join("\r\n")).into());
    if gesture == Gesture::Cut {
        types.insert(CUT_SELECTION.into(), CUT_MARK.into());
    }
    types.insert(PLAIN_TEXT_UTF8.into(), plain_lines(paths).into());
    types
}

pub(super) async fn pasted(args: Value) -> Result<Value, CmdError> {
    let Some(types) = args.get("types").and_then(Value::as_object) else {
        return Err(CmdError::bad_request(
            "types: the clipboard's offered types and their text".into(),
        ));
    };
    let Clipped { items, gesture } = clipped(types);
    let mounts = if items.iter().any(|item| uri_path::is_share(item)) {
        uri_path::gvfs_mounts().await
    } else {
        Vec::new()
    };
    let paths: Vec<String> = items
        .iter()
        .map(|item| local_path(item, &mounts))
        .collect::<Result<_, _>>()?;
    Ok(json!({"paths": paths, "cut": gesture == Gesture::Cut}))
}

fn local_path(item: &str, mounts: &[String]) -> Result<String, CmdError> {
    if item.starts_with('/') {
        return Ok(item.to_string());
    }
    if let Some(path) = uri_path::local_path(item, mounts) {
        return Ok(path);
    }
    if uri_path::is_share(item) {
        return Err(CmdError::new(
            "not_mounted",
            format!("{} isn't mounted", file_uri::percent_decode_lossy(item)),
        ));
    }
    Err(CmdError::new(
        "not_a_file",
        "Only files on this computer can be pasted here".into(),
    ))
}

fn clipped(types: &Map<String, Value>) -> Clipped {
    let typed = |name: &str| types.get(name).and_then(Value::as_str);
    if let Some(clipped) = typed(COPIED_FILES).and_then(copied_files) {
        return clipped;
    }
    if let Some(list) = typed(URI_LIST) {
        let cut = typed(CUT_SELECTION).is_some_and(|mark| mark.trim() == CUT_MARK);
        return Clipped {
            items: uri_list(list),
            gesture: if cut { Gesture::Cut } else { Gesture::Copy },
        };
    }
    let plain = typed(PLAIN_TEXT_UTF8).or_else(|| typed(PLAIN_TEXT));
    Clipped {
        items: plain.map(path_lines).unwrap_or_default(),
        gesture: Gesture::Copy,
    }
}

fn copied_files(text: &str) -> Option<Clipped> {
    let mut lines = text.lines().map(str::trim);
    let gesture = Gesture::from_word(lines.next()?)?;
    Some(Clipped {
        items: lines
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        gesture,
    })
}

fn uri_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(URI_LIST_COMMENT))
        .map(str::to_string)
        .collect()
}

fn path_lines(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let all_files = lines
        .iter()
        .all(|line| line.starts_with('/') || line.starts_with("file://"));
    if !all_files {
        return Vec::new();
    }
    lines.into_iter().map(str::to_string).collect()
}
