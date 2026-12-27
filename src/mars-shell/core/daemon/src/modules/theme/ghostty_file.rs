use std::io;
use std::path::Path;

use rustix::process::Signal;

use crate::util;
use crate::util::atomic_file::placed;

const GHOSTTY: &str = "ghostty";

pub fn ghostty_file_follows(file: &Path, text: Option<&str>) -> io::Result<()> {
    if placed(file, text)? {
        util::signal_each_named(GHOSTTY, Signal::USR2);
    }
    Ok(())
}
