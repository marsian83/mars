use std::fmt;
use std::io;

use crate::runner::LockedBytes;

const TEMPORARY_KEY_BYTES: usize = 64;

pub struct TemporaryKey(LockedBytes);

impl TemporaryKey {
    pub fn generate() -> io::Result<Self> {
        LockedBytes::random(TEMPORARY_KEY_BYTES).map(Self)
    }

    #[must_use]
    pub fn bytes(&self) -> &LockedBytes {
        &self.0
    }
}

impl fmt::Debug for TemporaryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<temporary key>")
    }
}
