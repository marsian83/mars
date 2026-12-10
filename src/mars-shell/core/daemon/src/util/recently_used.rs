use std::fs;
use std::path::Path;
use std::time::SystemTime;

#[must_use]
pub fn touched(file: &Path) -> bool {
    fs::File::options()
        .write(true)
        .open(file)
        .and_then(|opened| opened.set_modified(SystemTime::now()))
        .is_ok()
}
