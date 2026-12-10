use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::mpsc::Sender;
use std::thread;

use super::MANIFEST;
use super::MANIFEST_SIGNATURE;
use super::Manifest;
use super::MediumError;
use super::check_signature;
use super::idle_io;
use super::sha256_of;
use crate::progress::Progress;
use crate::progress::ProgressReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediumChecked {
    pub files: usize,
    pub bytes: u64,
}

pub fn verify_medium(
    medium_root: &Path,
    release_key: &str,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<MediumChecked, MediumError> {
    let manifest = signed_manifest(medium_root, release_key)?;
    check_sizes(medium_root, &manifest)?;
    let total_bytes = manifest.total_bytes();
    let mut report = ProgressReport::new(total_bytes, on_progress);
    hash_at_idle_priority(medium_root, &manifest, cancel, &mut report)?;
    report.finish();
    Ok(MediumChecked {
        files: manifest.files().len(),
        bytes: total_bytes,
    })
}

fn signed_manifest(medium_root: &Path, release_key: &str) -> Result<Manifest, MediumError> {
    let manifest = read_text(medium_root, Path::new(MANIFEST))?;
    let signature = read_text(medium_root, Path::new(MANIFEST_SIGNATURE))?;
    check_signature(manifest.as_bytes(), &signature, release_key)?;
    manifest.parse()
}

fn read_text(medium_root: &Path, relative: &Path) -> Result<String, MediumError> {
    fs::read_to_string(medium_root.join(relative))
        .map_err(|source| MediumError::read(relative, source))
}

fn check_sizes(medium_root: &Path, manifest: &Manifest) -> Result<(), MediumError> {
    for listed in manifest.files() {
        let found = fs::metadata(medium_root.join(&listed.path))
            .map_err(|source| MediumError::read(&listed.path, source))?
            .len();
        if found != listed.bytes {
            return Err(MediumError::WrongSize {
                path: listed.path.clone(),
                expected: listed.bytes,
                found,
            });
        }
    }
    Ok(())
}

fn hash_at_idle_priority(
    medium_root: &Path,
    manifest: &Manifest,
    cancel: &AtomicBool,
    report: &mut ProgressReport<'_>,
) -> Result<(), MediumError> {
    let (read_tx, read_rx) = mpsc::channel();
    thread::scope(|scope| {
        let hasher = thread::Builder::new()
            .name("medium-check".to_owned())
            .spawn_scoped(scope, move || {
                idle_io::lower_this_thread_to_idle().map_err(MediumError::Priority)?;
                hash_listed_files(medium_root, manifest, cancel, &read_tx)
            })
            .map_err(MediumError::Resources)?;
        for bytes in &read_rx {
            report.advance(bytes);
        }
        hasher.join().expect("the medium check never panics")
    })
}

fn hash_listed_files(
    medium_root: &Path,
    manifest: &Manifest,
    cancel: &AtomicBool,
    read_tx: &Sender<u64>,
) -> Result<(), MediumError> {
    for listed in manifest.files() {
        let sha256 = sha256_of(&medium_root.join(&listed.path), cancel, &mut |bytes| {
            send_if_listening(read_tx, bytes);
        })
        .map_err(|source| MediumError::read(&listed.path, source))?;
        match sha256 {
            None => return Err(MediumError::Cancelled),
            Some(sha256) if sha256 != listed.sha256 => {
                return Err(MediumError::Damaged {
                    path: listed.path.clone(),
                });
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn send_if_listening(read_tx: &Sender<u64>, bytes: u64) {
    read_tx.send(bytes).ok();
}
