use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use super::SealError;
use super::listing::listed_files;
use super::tool::run_tool;
use crate::medium::MANIFEST;
use crate::medium::MANIFEST_SIGNATURE;
use crate::medium::Manifest;
use crate::medium::MediumError;
use crate::medium::check_signature;

const MINISIGN: &str = "/usr/bin/minisign";

pub fn write_manifest(
    medium_root: &Path,
    listed: &[PathBuf],
    secret_key: &Path,
    public_key: &Path,
) -> Result<Manifest, SealError> {
    let manifest = Manifest::from_files(listed_files(medium_root, listed)?);
    let manifest_path = medium_root.join(MANIFEST);
    let signature_path = medium_root.join(MANIFEST_SIGNATURE);
    let write_error = |source| SealError::Write {
        path: manifest_path.clone(),
        source,
    };
    if let Some(folder) = manifest_path.parent() {
        fs::create_dir_all(folder).map_err(write_error)?;
    }
    fs::write(&manifest_path, manifest.to_string()).map_err(write_error)?;
    run_tool(
        MINISIGN,
        Command::new(MINISIGN)
            .arg("-S")
            .arg("-s")
            .arg(secret_key)
            .arg("-m")
            .arg(&manifest_path)
            .arg("-x")
            .arg(&signature_path),
    )?;
    check_own_signature(&manifest_path, &signature_path, public_key)?;
    Ok(manifest)
}

fn check_own_signature(
    manifest_path: &Path,
    signature_path: &Path,
    public_key: &Path,
) -> Result<(), SealError> {
    let read = |path: &Path| {
        fs::read_to_string(path).map_err(|source| SealError::Read {
            path: path.to_owned(),
            source,
        })
    };
    let manifest = read(manifest_path)?;
    let signature = read(signature_path)?;
    let public_key_file = read(public_key)?;
    let self_check_error = |source| SealError::SelfCheck {
        public_key: public_key.to_owned(),
        source,
    };
    let release_key = public_key_file
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .ok_or_else(|| self_check_error(MediumError::BadReleaseKey))?;
    check_signature(manifest.as_bytes(), &signature, release_key).map_err(self_check_error)
}
