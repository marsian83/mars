use std::fs::File;
use std::io;
use std::io::ErrorKind;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use sha2::Digest;
use sha2::Sha256;

const CHUNK_BYTES: usize = 1 << 20;

pub(crate) fn sha256_of(
    path: &Path,
    cancel: &AtomicBool,
    on_read: &mut dyn FnMut(u64),
) -> io::Result<Option<[u8; 32]>> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let read = match file.read(&mut chunk) {
            Ok(0) => return Ok(Some(hasher.finalize().into())),
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        hasher.update(&chunk[..read]);
        on_read(read as u64);
    }
}
