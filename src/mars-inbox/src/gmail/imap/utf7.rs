const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";

pub(super) fn from_utf7(name: &str) -> String {
    let mut read = String::new();
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        read.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            read.push_str(&rest[start..]);
            return read;
        };
        let encoded = &after[..end];
        if encoded.is_empty() {
            read.push('&');
        } else {
            let bytes = from_base64(encoded);
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            read.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &after[end + 1..];
    }
    read.push_str(rest);
    read
}

pub(crate) fn to_utf7(name: &str) -> String {
    let mut spelled = String::new();
    let mut pending: Vec<u16> = Vec::new();
    let flush = |pending: &mut Vec<u16>, spelled: &mut String| {
        if !pending.is_empty() {
            let bytes: Vec<u8> = pending.iter().flat_map(|unit| unit.to_be_bytes()).collect();
            spelled.push('&');
            spelled.push_str(&to_base64(&bytes));
            spelled.push('-');
            pending.clear();
        }
    };
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut pending, &mut spelled);
            match c {
                '&' => spelled.push_str("&-"),
                _ => spelled.push(c),
            }
        } else {
            pending.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut pending, &mut spelled);
    spelled
}

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(BASE64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn from_base64(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes() {
        let Some((value, _)) = (0_u32..).zip(BASE64).find(|(_, b)| **b == c) else {
            continue;
        };
        bits = bits << 6 | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count).to_le_bytes()[0]);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::{from_utf7, to_utf7};

    #[test]
    fn a_label_reads_as_its_name_and_goes_back_as_imap_spells_it() {
        assert_eq!(from_utf7("Caf&AOk-"), "Café");
        assert_eq!(from_utf7("Work/Clients &- Co"), "Work/Clients & Co");
        assert_eq!(from_utf7("&ZeVnLIqe-"), "日本語");
        assert_eq!(to_utf7("Café"), "Caf&AOk-");
        assert_eq!(to_utf7("日本語"), "&ZeVnLIqe-");
        assert_eq!(to_utf7("A & B"), "A &- B");
        assert_eq!(to_utf7("Notes"), "Notes");
        assert_eq!(from_utf7(&to_utf7("Reisen 🌍 2026")), "Reisen 🌍 2026");
    }
}
