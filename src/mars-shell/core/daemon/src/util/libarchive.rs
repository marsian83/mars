use std::ffi::CStr;
use std::ffi::CString;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_long;
use std::ffi::c_void;
use std::io;
use std::mem;
use std::sync::Once;

use thiserror::Error;

use super::disk_space::is_disk_full;
use super::dynamic_library::DynamicLibrary;
use super::dynamic_library::LoadError;

const LIBARCHIVE: &CStr = c"libarchive.so.13";
const NAMES_AS_STORED: &CStr = c"C.UTF-8";
const LC_CTYPE: c_int = 0;
const OK: c_int = 0;
const END: c_int = 1;
const WARN: c_int = -20;
const FATAL: c_int = -30;
const BLOCK_BYTES: usize = 64 * 1024;
const ALL_FILTERS: c_int = -1;
const NO_FILTER: c_int = 0;
const TYPE_MASK: u32 = 0o170_000;
const REGULAR: u32 = 0o100_000;
const SYMLINK: u32 = 0o120_000;
const FOLDER: u32 = 0o040_000;

pub const EXTRACT_SAFELY: c_int = 0x0004 | 0x0100 | 0x0200 | 0x1_0000;

type Archive = *mut c_void;
type Entry = *mut c_void;
type NewArchive = unsafe extern "C" fn() -> Archive;
type OnArchive = unsafe extern "C" fn(Archive) -> c_int;
type WithText = unsafe extern "C" fn(Archive, *const c_char) -> c_int;
type OpenFile = unsafe extern "C" fn(Archive, *const c_char, usize) -> c_int;
type NextHeader = unsafe extern "C" fn(Archive, *mut Entry) -> c_int;
type ReadData = unsafe extern "C" fn(Archive, *mut c_void, usize) -> isize;
type WriteData = unsafe extern "C" fn(Archive, *const c_void, usize) -> isize;
type ArchiveText = unsafe extern "C" fn(Archive) -> *const c_char;
type FilterBytes = unsafe extern "C" fn(Archive, c_int) -> i64;
type ArchiveInt = unsafe extern "C" fn(Archive) -> c_int;
type FilterCode = unsafe extern "C" fn(Archive, c_int) -> c_int;
type SetOptions = unsafe extern "C" fn(Archive, c_int) -> c_int;
type WriteHeader = unsafe extern "C" fn(Archive, Entry) -> c_int;
type EntryText = unsafe extern "C" fn(Entry) -> *const c_char;
type EntryInt = unsafe extern "C" fn(Entry) -> c_int;
type EntryI64 = unsafe extern "C" fn(Entry) -> i64;
type EntryTime = unsafe extern "C" fn(Entry) -> i64;
type EntryNanos = unsafe extern "C" fn(Entry) -> c_long;
type EntryMode = unsafe extern "C" fn(Entry) -> u32;
type EntrySetText = unsafe extern "C" fn(Entry, *const c_char);

unsafe extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
}

#[derive(Debug, Error)]
#[error("{message}")]
pub struct ArchiveError {
    pub message: String,
    pub needs_password: bool,
    pub disk_full: bool,
}

pub struct Libarchive {
    read_new: NewArchive,
    support_filters: OnArchive,
    support_formats: OnArchive,
    support_raw_format: OnArchive,
    add_passphrase: WithText,
    open_filename: OpenFile,
    next_header: NextHeader,
    read_data: ReadData,
    read_free: OnArchive,
    error_string: ArchiveText,
    error_number: ArchiveInt,
    format_name: ArchiveText,
    format_code: ArchiveInt,
    filter_count: ArchiveInt,
    filter_code: FilterCode,
    filter_bytes: FilterBytes,
    disk_new: NewArchive,
    disk_set_options: SetOptions,
    write_header: WriteHeader,
    write_data: WriteData,
    finish_entry: OnArchive,
    write_free: OnArchive,
    pathname: EntryText,
    symlink: EntryText,
    hardlink: EntryText,
    set_pathname: EntrySetText,
    set_hardlink: EntrySetText,
    size: EntryI64,
    size_is_set: EntryInt,
    mtime: EntryTime,
    mtime_nanos: EntryNanos,
    mode: EntryMode,
    is_encrypted: EntryInt,
    #[expect(
        dead_code,
        reason = "held so the functions above stay loaded; dropped last"
    )]
    library: DynamicLibrary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    Link(Vec<u8>),
    HardLink(Vec<u8>),
    Other,
}

#[derive(Clone, Debug)]
pub struct Header {
    pub name: Vec<u8>,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub modified_ns: i128,
    pub encrypted: bool,
}

pub struct Reader<'lib> {
    lib: &'lib Libarchive,
    handle: Archive,
    entry: Entry,
}

pub struct DiskWriter<'lib> {
    lib: &'lib Libarchive,
    handle: Archive,
}

fn names_as_stored() {
    static SET: Once = Once::new();
    // SAFETY: runs once, before any name is converted; the locale name is a C string.
    SET.call_once(|| unsafe {
        setlocale(LC_CTYPE, NAMES_AS_STORED.as_ptr());
    });
}

fn owned_text(text: *const c_char) -> Option<Vec<u8>> {
    if text.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string valid until the next call; copied out at once.
    Some(unsafe { CStr::from_ptr(text) }.to_bytes().to_vec())
}

impl Libarchive {
    #[expect(
        clippy::too_many_lines,
        reason = "one table of the library's symbols, read in one place"
    )]
    pub fn load() -> Result<Libarchive, LoadError> {
        names_as_stored();
        let library = DynamicLibrary::open(LIBARCHIVE)?;
        let found = |name: &CStr| library.symbol(name);
        // SAFETY: each type is the symbol's signature in archive.h / archive_entry.h.
        unsafe {
            Ok(Libarchive {
                read_new: mem::transmute::<*mut c_void, NewArchive>(found(c"archive_read_new")?),
                support_filters: mem::transmute::<*mut c_void, OnArchive>(found(
                    c"archive_read_support_filter_all",
                )?),
                support_formats: mem::transmute::<*mut c_void, OnArchive>(found(
                    c"archive_read_support_format_all",
                )?),
                support_raw_format: mem::transmute::<*mut c_void, OnArchive>(found(
                    c"archive_read_support_format_raw",
                )?),
                add_passphrase: mem::transmute::<*mut c_void, WithText>(found(
                    c"archive_read_add_passphrase",
                )?),
                open_filename: mem::transmute::<*mut c_void, OpenFile>(found(
                    c"archive_read_open_filename",
                )?),
                next_header: mem::transmute::<*mut c_void, NextHeader>(found(
                    c"archive_read_next_header",
                )?),
                read_data: mem::transmute::<*mut c_void, ReadData>(found(c"archive_read_data")?),
                read_free: mem::transmute::<*mut c_void, OnArchive>(found(c"archive_read_free")?),
                error_string: mem::transmute::<*mut c_void, ArchiveText>(found(
                    c"archive_error_string",
                )?),
                error_number: mem::transmute::<*mut c_void, ArchiveInt>(found(c"archive_errno")?),
                format_name: mem::transmute::<*mut c_void, ArchiveText>(found(
                    c"archive_format_name",
                )?),
                format_code: mem::transmute::<*mut c_void, ArchiveInt>(found(c"archive_format")?),
                filter_count: mem::transmute::<*mut c_void, ArchiveInt>(found(
                    c"archive_filter_count",
                )?),
                filter_code: mem::transmute::<*mut c_void, FilterCode>(found(
                    c"archive_filter_code",
                )?),
                filter_bytes: mem::transmute::<*mut c_void, FilterBytes>(found(
                    c"archive_filter_bytes",
                )?),
                disk_new: mem::transmute::<*mut c_void, NewArchive>(found(
                    c"archive_write_disk_new",
                )?),
                disk_set_options: mem::transmute::<*mut c_void, SetOptions>(found(
                    c"archive_write_disk_set_options",
                )?),
                write_header: mem::transmute::<*mut c_void, WriteHeader>(found(
                    c"archive_write_header",
                )?),
                write_data: mem::transmute::<*mut c_void, WriteData>(found(c"archive_write_data")?),
                finish_entry: mem::transmute::<*mut c_void, OnArchive>(found(
                    c"archive_write_finish_entry",
                )?),
                write_free: mem::transmute::<*mut c_void, OnArchive>(found(c"archive_write_free")?),
                pathname: mem::transmute::<*mut c_void, EntryText>(found(
                    c"archive_entry_pathname",
                )?),
                symlink: mem::transmute::<*mut c_void, EntryText>(found(c"archive_entry_symlink")?),
                hardlink: mem::transmute::<*mut c_void, EntryText>(found(
                    c"archive_entry_hardlink",
                )?),
                set_pathname: mem::transmute::<*mut c_void, EntrySetText>(found(
                    c"archive_entry_set_pathname",
                )?),
                set_hardlink: mem::transmute::<*mut c_void, EntrySetText>(found(
                    c"archive_entry_set_hardlink",
                )?),
                size: mem::transmute::<*mut c_void, EntryI64>(found(c"archive_entry_size")?),
                size_is_set: mem::transmute::<*mut c_void, EntryInt>(found(
                    c"archive_entry_size_is_set",
                )?),
                mtime: mem::transmute::<*mut c_void, EntryTime>(found(c"archive_entry_mtime")?),
                mtime_nanos: mem::transmute::<*mut c_void, EntryNanos>(found(
                    c"archive_entry_mtime_nsec",
                )?),
                mode: mem::transmute::<*mut c_void, EntryMode>(found(c"archive_entry_mode")?),
                is_encrypted: mem::transmute::<*mut c_void, EntryInt>(found(
                    c"archive_entry_is_encrypted",
                )?),
                library,
            })
        }
    }

    fn error_of(&self, handle: Archive) -> ArchiveError {
        // SAFETY: handle is a live archive owned by the caller.
        let text = owned_text(unsafe { (self.error_string)(handle) });
        let message = text.map_or_else(
            || "the archive can't be read".to_string(),
            |text| String::from_utf8_lossy(&text).into_owned(),
        );
        let lowered = message.to_lowercase();
        let needs_password = lowered.contains("passphrase") || lowered.contains("encrypted");
        // SAFETY: handle is a live archive owned by the caller.
        let number = unsafe { (self.error_number)(handle) };
        ArchiveError {
            message,
            needs_password,
            disk_full: is_disk_full(&io::Error::from_raw_os_error(number)),
        }
    }
}

impl Reader<'_> {
    pub fn open<'lib>(
        lib: &'lib Libarchive,
        path: &CStr,
        password: Option<&CStr>,
    ) -> Result<Reader<'lib>, ArchiveError> {
        Reader::open_formats(lib, path, password, lib.support_formats)
    }

    pub fn open_stream<'lib>(
        lib: &'lib Libarchive,
        path: &CStr,
    ) -> Result<Reader<'lib>, ArchiveError> {
        Reader::open_formats(lib, path, None, lib.support_raw_format)
    }

    fn open_formats<'lib>(
        lib: &'lib Libarchive,
        path: &CStr,
        password: Option<&CStr>,
        support_formats: OnArchive,
    ) -> Result<Reader<'lib>, ArchiveError> {
        // SAFETY: archive_read_new takes nothing; a null result is checked below.
        let handle = unsafe { (lib.read_new)() };
        if handle.is_null() {
            return Err(ArchiveError {
                message: "out of memory".into(),
                needs_password: false,
                disk_full: false,
            });
        }
        let reader = Reader {
            lib,
            handle,
            entry: std::ptr::null_mut(),
        };
        // SAFETY: handle is live and unopened; libarchive copies both C strings.
        let opened = unsafe {
            (lib.support_filters)(handle);
            support_formats(handle);
            if let Some(password) = password {
                (lib.add_passphrase)(handle, password.as_ptr());
            }
            (lib.open_filename)(handle, path.as_ptr(), BLOCK_BYTES)
        };
        if opened != OK {
            return Err(lib.error_of(handle));
        }
        Ok(reader)
    }

    #[expect(
        clippy::should_implement_trait,
        reason = "reading a header can fail, which an Iterator has no way to say"
    )]
    pub fn next(&mut self) -> Result<Option<Header>, ArchiveError> {
        let mut entry: Entry = std::ptr::null_mut();
        // SAFETY: the handle is open; libarchive fills entry with an entry it owns.
        let status = unsafe { (self.lib.next_header)(self.handle, &raw mut entry) };
        match status {
            END => return Ok(None),
            OK | WARN => {}
            _ => return Err(self.lib.error_of(self.handle)),
        }
        self.entry = entry;
        Ok(Some(self.header()))
    }

    fn header(&self) -> Header {
        let lib = self.lib;
        let entry = self.entry;
        // SAFETY: entry is the live entry the last next_header returned.
        unsafe {
            let mode = (lib.mode)(entry);
            let kind = match (owned_text((lib.hardlink)(entry)), mode & TYPE_MASK) {
                (Some(target), _) => EntryKind::HardLink(target),
                (None, REGULAR) => EntryKind::File,
                (None, FOLDER) => EntryKind::Folder,
                (None, SYMLINK) => {
                    EntryKind::Link(owned_text((lib.symlink)(entry)).unwrap_or_default())
                }
                (None, _) => EntryKind::Other,
            };
            Header {
                name: owned_text((lib.pathname)(entry)).unwrap_or_default(),
                kind,
                size: ((lib.size_is_set)(entry) != 0)
                    .then(|| u64::try_from((lib.size)(entry)).unwrap_or(0)),
                modified_ns: i128::from((lib.mtime)(entry)) * 1_000_000_000
                    + i128::from((lib.mtime_nanos)(entry)),
                encrypted: (lib.is_encrypted)(entry) > 0,
            }
        }
    }

    pub fn read(&mut self, into: &mut [u8]) -> Result<usize, ArchiveError> {
        // SAFETY: the handle is positioned at an entry; into is a writable buffer of its length.
        let read =
            unsafe { (self.lib.read_data)(self.handle, into.as_mut_ptr().cast(), into.len()) };
        usize::try_from(read).map_err(|_| self.lib.error_of(self.handle))
    }

    #[must_use]
    pub fn consumed(&self) -> u64 {
        // SAFETY: the handle is open; -1 asks for the bytes read from the file itself.
        let bytes = unsafe { (self.lib.filter_bytes)(self.handle, ALL_FILTERS) };
        u64::try_from(bytes).unwrap_or(0)
    }

    #[must_use]
    pub fn format(&self) -> String {
        // SAFETY: the handle is open.
        owned_text(unsafe { (self.lib.format_name)(self.handle) })
            .map(|name| String::from_utf8_lossy(&name).into_owned())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn format_code(&self) -> c_int {
        // SAFETY: the handle is open.
        unsafe { (self.lib.format_code)(self.handle) }
    }

    #[must_use]
    pub fn filter_codes(&self) -> Vec<c_int> {
        // SAFETY: the handle is open; every index below the count names one of its filters.
        unsafe {
            (0..(self.lib.filter_count)(self.handle))
                .map(|filter| (self.lib.filter_code)(self.handle, filter))
                .collect()
        }
    }

    #[must_use]
    pub fn is_compressed(&self) -> bool {
        self.filter_codes().iter().any(|&code| code != NO_FILTER)
    }

    pub fn rename_entry(&mut self, path: &CStr, hard_link: Option<&CStr>) {
        // SAFETY: entry is the current live entry; libarchive copies both strings.
        unsafe {
            (self.lib.set_pathname)(self.entry, path.as_ptr());
            if let Some(target) = hard_link {
                (self.lib.set_hardlink)(self.entry, target.as_ptr());
            }
        }
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle came from archive_read_new and is freed once.
        unsafe { (self.lib.read_free)(self.handle) };
    }
}

impl DiskWriter<'_> {
    pub fn new(lib: &Libarchive, options: c_int) -> Result<DiskWriter<'_>, ArchiveError> {
        // SAFETY: archive_write_disk_new takes nothing; a null result is checked.
        let handle = unsafe { (lib.disk_new)() };
        if handle.is_null() {
            return Err(ArchiveError {
                message: "out of memory".into(),
                needs_password: false,
                disk_full: false,
            });
        }
        // SAFETY: handle is a live disk writer.
        unsafe { (lib.disk_set_options)(handle, options) };
        Ok(DiskWriter { lib, handle })
    }

    pub fn begin(&mut self, from: &Reader<'_>) -> Result<bool, ArchiveError> {
        // SAFETY: from.entry is the reader's current live entry; the writer copies it.
        match unsafe { (self.lib.write_header)(self.handle, from.entry) } {
            OK | WARN => Ok(true),
            FATAL => Err(self.lib.error_of(self.handle)),
            _ => {
                let refused = self.lib.error_of(self.handle);
                if refused.disk_full {
                    Err(refused)
                } else {
                    Ok(false)
                }
            }
        }
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), ArchiveError> {
        // SAFETY: bytes is a readable buffer of its length.
        let written =
            unsafe { (self.lib.write_data)(self.handle, bytes.as_ptr().cast(), bytes.len()) };
        match usize::try_from(written) {
            Ok(count) if count == bytes.len() => Ok(()),
            _ => Err(self.lib.error_of(self.handle)),
        }
    }

    pub fn finish(&mut self) -> Result<(), ArchiveError> {
        // SAFETY: the handle is live.
        match unsafe { (self.lib.finish_entry)(self.handle) } {
            OK | WARN => Ok(()),
            _ => Err(self.lib.error_of(self.handle)),
        }
    }
}

impl Drop for DiskWriter<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle came from archive_write_disk_new and is freed once.
        unsafe { (self.lib.write_free)(self.handle) };
    }
}

#[must_use]
pub fn c_text(bytes: &[u8]) -> Option<CString> {
    CString::new(bytes).ok()
}
