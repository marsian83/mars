use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use serde_json::{Value, json};

use super::super::names::{Legacy, is_within, shown_path};
use super::super::note::{ArchiveNote, Ticker, fraction_of};
use super::super::sevenzip;
use super::refusal::{Refusal, refusal};
use super::{archive_arg, loaded, password_arg, size_of};
use crate::util::helper_child::Request;
use crate::util::libarchive::{
    DiskWriter, EXTRACT_SAFELY, EntryKind, Header, Libarchive, Reader, c_text,
};
use crate::util::wire_path::path_from_wire;

const COPY_BYTES: usize = 256 * 1024;

pub(in super::super) struct Picks {
    pub inner: Vec<String>,
    pub strip: String,
    pub stream_as: Option<String>,
}

impl Picks {
    fn of(args: &Value) -> Picks {
        let texts = |value: &Value| -> Vec<String> {
            value
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        Picks {
            inner: texts(&args["picks"]),
            strip: args["strip"].as_str().unwrap_or_default().to_string(),
            stream_as: args["stream_as"].as_str().map(str::to_string),
        }
    }

    fn wants(&self, shown: &str) -> bool {
        self.inner.is_empty() || self.inner.iter().any(|pick| is_within(shown, pick))
    }

    pub(in super::super) fn landing(&self, shown: &str) -> Option<String> {
        if let Some(name) = &self.stream_as {
            return Some(name.clone());
        }
        if self.strip.is_empty() {
            return Some(shown.to_string());
        }
        shown
            .strip_prefix(self.strip.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .map(str::to_string)
    }

    fn landing_if_wanted(&self, shown: &str) -> Option<String> {
        if shown.is_empty() || !self.wants(shown) {
            return None;
        }
        self.landing(shown)
    }
}

struct Budget {
    limit: u64,
    written: u64,
}

impl Budget {
    fn admits(&self, header: &Header) -> Result<(), Refusal> {
        if header
            .size
            .is_some_and(|declared| self.written.saturating_add(declared) > self.limit)
        {
            return Err(refusal("bomb", "The archive unpacks to more than it says"));
        }
        Ok(())
    }
}

pub(super) fn extracted(request: &Request) -> Result<Value, Refusal> {
    let args = &request.args;
    let archive = archive_arg(args)?;
    std::env::set_current_dir(
        path_from_wire(&args["into"]).ok_or_else(|| refusal("bad_request", "into: a folder"))?,
    )?;
    let picks = Picks::of(args);
    let budget = Budget {
        limit: args["limit"].as_u64().unwrap_or(u64::MAX),
        written: 0,
    };
    let done = match by_the_tool(request, &archive, &picks, budget.limit) {
        Some(done) => done,
        None => library_extracted(request, &archive, &picks, budget),
    }?;
    request.note(ArchiveNote::progress(1.0).wire());
    Ok(done)
}

fn library_extracted(
    request: &Request,
    archive: &CStr,
    picks: &Picks,
    budget: Budget,
) -> Result<Value, Refusal> {
    let lib = loaded()?;
    let mut reader = opened(&lib, archive, request, picks)?;
    let mut unpacking = Unpacking {
        request,
        picks,
        archive_size: size_of(archive),
        ticker: Ticker::new(),
        buffer: vec![0_u8; COPY_BYTES],
        budget,
        writer: DiskWriter::new(&lib, EXTRACT_SAFELY)?,
        entries: 0,
        refused: 0,
        lost_links: 0,
        first_link_to_unpicked: HashMap::new(),
    };
    unpacking.picked(&mut reader)?;
    if !unpacking.first_link_to_unpicked.is_empty() {
        unpacking.linked_to_unpicked(&mut opened(&lib, archive, request, picks)?)?;
    }
    Ok(json!({
        "bytes": unpacking.budget.written,
        "entries": unpacking.entries,
        "refused": unpacking.refused,
        "lost_links": unpacking.lost_links,
    }))
}

fn opened<'lib>(
    lib: &'lib Libarchive,
    archive: &CStr,
    request: &Request,
    picks: &Picks,
) -> Result<Reader<'lib>, Refusal> {
    if picks.stream_as.is_none() {
        return Ok(Reader::open(
            lib,
            archive,
            password_arg(&request.args).as_deref(),
        )?);
    }
    let reader = Reader::open_stream(lib, archive)?;
    if !reader.is_compressed() {
        return Err(refusal("unreadable", "It isn't a compressed file"));
    }
    Ok(reader)
}

fn by_the_tool(
    request: &Request,
    archive: &CStr,
    picks: &Picks,
    limit: u64,
) -> Option<Result<Value, Refusal>> {
    let password = request.args["password"].as_str()?;
    let path = Path::new(OsStr::from_bytes(archive.to_bytes()));
    sevenzip::is_seven_zip(path).then(|| {
        let mut ticker = Ticker::new();
        let mut noted = |fraction| {
            if ticker.due(fraction) {
                request.note(ArchiveNote::progress(fraction).wire());
            }
        };
        sevenzip::extracted(path, password, picks, limit, &mut noted)
    })
}

struct Unpacking<'run> {
    request: &'run Request,
    picks: &'run Picks,
    archive_size: u64,
    ticker: Ticker,
    buffer: Vec<u8>,
    budget: Budget,
    writer: DiskWriter<'run>,
    entries: u64,
    refused: u64,
    lost_links: u64,
    first_link_to_unpicked: HashMap<String, String>,
}

impl Unpacking<'_> {
    fn tick(&mut self, reader: &Reader<'_>) {
        let fraction = fraction_of(reader.consumed(), self.archive_size);
        if self.ticker.due(fraction) {
            self.request.note(ArchiveNote::progress(fraction).wire());
        }
    }

    fn picked(&mut self, reader: &mut Reader<'_>) -> Result<(), Refusal> {
        let legacy = Legacy::for_format(&reader.format());
        while let Some(header) = reader.next()? {
            self.tick(reader);
            let Some(landing) = shown_path(&header.name, legacy)
                .and_then(|shown| self.picks.landing_if_wanted(&shown))
            else {
                continue;
            };
            let EntryKind::HardLink(target) = &header.kind else {
                self.written(reader, &header, &landing, None)?;
                continue;
            };
            let Some(target) = shown_path(target, legacy) else {
                self.refused += 1;
                continue;
            };
            if let Some(target) = self.picks.landing_if_wanted(&target) {
                self.written(reader, &header, &landing, Some(&target))?;
            } else {
                self.first_link_to_unpicked.entry(target).or_insert(landing);
            }
        }
        Ok(())
    }

    fn linked_to_unpicked(&mut self, reader: &mut Reader<'_>) -> Result<(), Refusal> {
        let legacy = Legacy::for_format(&reader.format());
        let mut landed = HashSet::new();
        while let Some(header) = reader.next()? {
            self.tick(reader);
            let Some(shown) = shown_path(&header.name, legacy) else {
                continue;
            };
            if header.kind == EntryKind::File
                && let Some(first_link) = self.first_link_to_unpicked.get(&shown).cloned()
            {
                self.written(reader, &header, &first_link, None)?;
                landed.insert(shown);
                continue;
            }
            let EntryKind::HardLink(target) = &header.kind else {
                continue;
            };
            let Some(target) = shown_path(target, legacy) else {
                continue;
            };
            let (Some(first_link), Some(landing)) = (
                self.first_link_to_unpicked.get(&target).cloned(),
                self.picks.landing_if_wanted(&shown),
            ) else {
                continue;
            };
            if !landed.contains(&target) {
                self.lost_links += 1;
            } else if landing != first_link {
                self.written(reader, &header, &landing, Some(&first_link))?;
            }
        }
        Ok(())
    }

    fn written(
        &mut self,
        reader: &mut Reader<'_>,
        header: &Header,
        landing: &str,
        hard_link: Option<&str>,
    ) -> Result<(), Refusal> {
        let Some(landing) = c_text(landing.as_bytes()) else {
            return Ok(());
        };
        let hard_link = hard_link.and_then(|target| c_text(target.as_bytes()));
        self.budget.admits(header)?;
        reader.rename_entry(&landing, hard_link.as_deref());
        if !self.writer.begin(reader)? {
            self.refused += 1;
            return Ok(());
        }
        if header.kind == EntryKind::File {
            self.copied(reader, header)?;
        }
        self.writer.finish()?;
        self.entries += 1;
        Ok(())
    }

    fn copied(&mut self, reader: &mut Reader<'_>, header: &Header) -> Result<(), Refusal> {
        let mut entry_bytes = 0_u64;
        loop {
            let read = reader.read(&mut self.buffer).map_err(|error| {
                if header.encrypted {
                    refusal("encrypted", error.message)
                } else {
                    Refusal::from(error)
                }
            })?;
            if read == 0 {
                return Ok(());
            }
            entry_bytes += read as u64;
            self.budget.written += read as u64;
            if header.size.is_some_and(|declared| entry_bytes > declared)
                || self.budget.written > self.budget.limit
            {
                return Err(refusal("bomb", "The archive unpacks to more than it says"));
            }
            self.writer.write(&self.buffer[..read])?;
            self.tick(reader);
        }
    }
}
