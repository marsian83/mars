pub const MIB: u64 = 1024 * 1024;
const SMALLEST_SECTOR_BYTES: u64 = 512;
const LARGEST_SECTOR_BYTES: u64 = 4096;

#[must_use]
pub fn is_supported_sector(bytes: u64) -> bool {
    bytes.is_power_of_two() && (SMALLEST_SECTOR_BYTES..=LARGEST_SECTOR_BYTES).contains(&bytes)
}

#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to a String never fails");
    }
    text
}
