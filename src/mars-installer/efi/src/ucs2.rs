pub(crate) fn until_nul(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut units = Vec::new();
    for pair in bytes.chunks_exact(2) {
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit == 0 {
            return Some(units);
        }
        units.push(unit);
    }
    None
}

pub(crate) fn with_nul(units: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(units.len() * 2 + 2);
    for unit in units.iter().chain([&0]) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}
