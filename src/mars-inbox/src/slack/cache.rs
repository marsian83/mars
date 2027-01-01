use std::path::Path;

use sha2::{Digest, Sha256};

use crate::store::hex;

pub(crate) fn cached(file: &Path) -> Option<String> {
    file.metadata()
        .is_ok_and(|m| m.len() > 0)
        .then(|| file.to_string_lossy().into_owned())
}

pub(crate) fn named_after(url: &str) -> String {
    hex(&Sha256::digest(url.as_bytes())[..12])
}
