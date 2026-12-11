use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::SHOW;
use super::request::Request;
use crate::hub::Hub;
use crate::modules::fileops::mounts::FILE_SYSTEM_LIMIT;
use crate::modules::files::archive::path::{is_browsable, is_stream_file};
use crate::modules::files::mime::MimeDb;
use crate::util::wire_path::{path_from_text, wire_path};

const UNPACK: &str = "fileops.extract";
const KEEP_BOTH: &str = "keep_both";

enum Opened {
    Stream,
    File,
    Folder,
}

pub(super) async fn opened(hub: Hub, request: Request) {
    let asked = request.clone();
    let apart = tokio::task::spawn_blocking(move || apart(request));
    let (mut rest, streams) = match tokio::time::timeout(FILE_SYSTEM_LIMIT, apart).await {
        Ok(Ok(found)) => found,
        _ => (asked, Vec::new()),
    };
    for stream in &streams {
        if let Err(msg) = unpack(&hub, stream).await {
            log::warn!("explorer: unpacking a compressed file: {msg}");
            rest.items.push(wire_path(stream).into_owned());
        }
    }
    if !rest.is_empty() {
        hub.tell("explorer", SHOW, json!(rest));
    }
}

fn apart(request: Request) -> (Request, Vec<PathBuf>) {
    let mime = MimeDb::load();
    let mut rest = Request {
        folders: Vec::new(),
        ..request
    };
    let mut streams = Vec::new();
    for folder in request.folders {
        let path = path_from_text(&folder);
        match what_is(&mime, &path) {
            Opened::Stream => streams.push(path),
            Opened::File => rest.items.push(folder),
            Opened::Folder => rest.folders.push(folder),
        }
    }
    (rest, streams)
}

fn what_is(mime: &MimeDb, path: &Path) -> Opened {
    if is_stream_file(path, mime) {
        return Opened::Stream;
    }
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
    match fs::metadata(path) {
        Ok(found) if !found.is_dir() && !is_browsable(mime, name) => Opened::File,
        _ => Opened::Folder,
    }
}

async fn unpack(hub: &Hub, stream: &Path) -> Result<(), String> {
    let into = stream.parent().ok_or("it has no folder")?;
    let asked = json!({
        "sources": [wire_path(stream)],
        "into": wire_path(into),
        "on_clash": KEEP_BOTH,
        "reveal": true,
    });
    hub.ask(UNPACK, asked)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.msg)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_files_and_plain_files_come_apart_from_the_folders_asked_for() {
        let root =
            std::env::temp_dir().join(format!("mars-explorer-streams-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("folder.gz")).unwrap();
        for name in ["notes.txt.gz", "a.zip", "b.tar.gz", "pic.svgz", "plain.txt"] {
            fs::write(root.join(name), b"x").unwrap();
        }
        let at = |name: &str| root.join(name).to_string_lossy().into_owned();
        let request = Request {
            folders: vec![
                at("notes.txt.gz"),
                at("folder.gz"),
                at("a.zip"),
                at("b.tar.gz"),
                at("pic.svgz"),
                at("plain.txt"),
                at("missing.gz"),
                "trash:".into(),
            ],
            items: vec![at("first")],
            token: Some("T".into()),
            ..Request::default()
        };
        let (rest, streams) = apart(request);
        assert_eq!(streams, [root.join("notes.txt.gz")]);
        assert_eq!(
            rest.folders,
            [
                at("folder.gz"),
                at("a.zip"),
                at("b.tar.gz"),
                at("missing.gz"),
                "trash:".into()
            ]
        );
        assert_eq!(rest.items, [at("first"), at("pic.svgz"), at("plain.txt")]);
        assert_eq!(rest.token.as_deref(), Some("T"));
        fs::remove_dir_all(root).unwrap();
    }
}
