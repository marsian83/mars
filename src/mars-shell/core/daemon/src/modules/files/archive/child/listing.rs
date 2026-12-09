use std::collections::HashSet;
use std::ffi::{CStr, CString, OsStr};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};

use super::super::names::{Legacy, shown_path};
use super::super::note::{ArchiveNote, NOTE_EVERY, Ticker, fraction_of};
use super::super::rebuild::Tool;
use super::super::sevenzip;
use super::refusal::{Refusal, refusal};
use super::{archive_arg, loaded, password_arg, size_of};
use crate::util::fingerprint::Fingerprint;
use crate::util::helper_child::Request;
use crate::util::libarchive::{EntryKind, Header, Reader};
use crate::util::wire_path::{path_from_wire, wire_path};

const ENTRIES_PER_NOTE: usize = 2_000;
const SEVEN_ZIP: &str = "7-Zip";

pub(super) fn listed(request: &Request) -> Result<Value, Refusal> {
    let archive = archive_arg(&request.args)?;
    let path = Path::new(OsStr::from_bytes(archive.as_bytes()));
    let identity = Fingerprint::read_through_links(path).ok();
    let mut body = match (
        read_listing(request, &archive),
        request.args["password"].as_str(),
    ) {
        (Err(refused), Some(password))
            if refused.code == "encrypted" && sevenzip::is_seven_zip(path) =>
        {
            let entries = sevenzip::listed(path, password)?;
            let count = entries.len();
            let note = ArchiveNote {
                fraction: 1.0,
                entries,
                format: SEVEN_ZIP.to_string(),
            };
            request.note(note.wire());
            json!({
                "format": SEVEN_ZIP,
                "count": count,
                "tool": Tool::SevenZip,
                "header_encrypted": true,
            })
        }
        (outcome, _) => outcome?,
    };
    body["identity"] = json!(identity);
    if Tool::is_signed_package(path) {
        body["tool"] = Value::Null;
    }
    Ok(body)
}
fn read_listing(request: &Request, archive: &CStr) -> Result<Value, Refusal> {
    let file_size = size_of(archive);
    let lib = loaded()?;
    let password = password_arg(&request.args);
    let mut reader = Reader::open(&lib, archive, password.as_deref())?;
    let mut batch = Vec::new();
    let mut count = 0_usize;
    let mut noted_at = Instant::now();
    while let Some(header) = reader.next()? {
        batch.push(entry_json(&header));
        count += 1;
        if batch.len() == ENTRIES_PER_NOTE || noted_at.elapsed() >= NOTE_EVERY {
            let note = ArchiveNote {
                fraction: fraction_of(reader.consumed(), file_size),
                entries: std::mem::take(&mut batch),
                format: reader.format(),
            };
            request.note(note.wire());
            noted_at = Instant::now();
        }
    }
    let last = ArchiveNote {
        fraction: 1.0,
        entries: batch,
        format: reader.format(),
    };
    request.note(last.wire());
    Ok(json!({
        "format": reader.format(),
        "count": count,
        "tool": Tool::writing(reader.format_code(), &reader.filter_codes()),
    }))
}

pub(in super::super) fn shown_names(
    archive: &Path,
    password: Option<&str>,
    noted: &mut dyn FnMut(f64),
) -> Result<HashSet<String>, Refusal> {
    let read = names_read(archive, password, noted);
    let (format, raw_names) = match (read, password) {
        (Err(refused), Some(password))
            if refused.code == "encrypted" && sevenzip::is_seven_zip(archive) =>
        {
            let entries = sevenzip::listed(archive, password)?;
            let names = entries
                .iter()
                .filter_map(|entry| path_from_wire(&entry[0]))
                .map(|path| path.into_os_string().into_vec())
                .collect();
            (SEVEN_ZIP.to_string(), names)
        }
        (read, _) => read?,
    };
    let legacy = Legacy::for_format(&format);
    let mut present = HashSet::new();
    for shown in raw_names.iter().filter_map(|raw| shown_path(raw, legacy)) {
        let mut at = shown.len();
        while present.insert(shown[..at].to_string()) {
            let Some(slash) = shown[..at].rfind('/') else {
                break;
            };
            at = slash;
        }
    }
    Ok(present)
}

fn names_read(
    archive: &Path,
    password: Option<&str>,
    noted: &mut dyn FnMut(f64),
) -> Result<(String, Vec<Vec<u8>>), Refusal> {
    let path = CString::new(archive.as_os_str().as_bytes())
        .map_err(|_| refusal("bad_request", "archive: a path"))?;
    let password = password.and_then(|text| CString::new(text).ok());
    let file_size = size_of(&path);
    let lib = loaded()?;
    let mut reader = Reader::open(&lib, &path, password.as_deref())?;
    let mut ticker = Ticker::new();
    let mut names = Vec::new();
    while let Some(header) = reader.next()? {
        names.push(header.name);
        let fraction = fraction_of(reader.consumed(), file_size);
        if ticker.due(fraction) {
            noted(fraction);
        }
    }
    Ok((reader.format(), names))
}

fn entry_json(header: &Header) -> Value {
    let kind = match &header.kind {
        EntryKind::File | EntryKind::HardLink(_) => "file",
        EntryKind::Folder => "folder",
        EntryKind::Link(_) => "link",
        EntryKind::Other => "other",
    };
    let modified_ms = i64::try_from(header.modified_ns / 1_000_000).unwrap_or(0);
    let name = wire_path(Path::new(OsStr::from_bytes(&header.name)));
    json!([name, kind, header.size, modified_ms, header.encrypted])
}
