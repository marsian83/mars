use std::fmt::Write;
use std::fs::File;
use std::io::Read;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

#[must_use]
pub fn random_hex() -> String {
    let mut bytes = [0_u8; 8];
    if File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .is_err()
    {
        bytes = clock_and_pid_bits().to_le_bytes();
    }
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("writing to a String never fails");
        hex
    })
}

fn clock_and_pid_bits() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let low_nanos = u64::try_from(nanos & u128::from(u64::MAX)).expect("masked to 64 bits");
    low_nanos ^ (u64::from(process::id()) << 32)
}
