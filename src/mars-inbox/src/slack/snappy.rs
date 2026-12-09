//! Raw (unframed) Snappy, as Firefox stores a large localStorage value: only reading it.
//!
//! The stream is the uncompressed length as a varint, then elements: a literal (its bytes
//! follow) or a copy of bytes already written, `offset` back, which may overlap what it
//! writes (a run).

use anyhow::{Result, bail};

/// Bigger than any localStorage value Firefox keeps (its quota is 5 MB per site).
const LIMIT: usize = 64 << 20;

pub fn decompress(input: &[u8]) -> Result<Vec<u8>> {
    let (length, mut at) = varint(input)?;
    if length > LIMIT {
        bail!("snappy: {length} bytes is more than a localStorage value holds");
    }
    let mut out = Vec::with_capacity(length);
    while at < input.len() {
        let tag = input[at];
        at += 1;
        match tag & 3 {
            0 => {
                let mut len = usize::from(tag >> 2);
                if len >= 60 {
                    let extra = len - 59;
                    let bytes = input
                        .get(at..at + extra)
                        .ok_or_else(|| anyhow::anyhow!("snappy: cut short"))?;
                    len = bytes
                        .iter()
                        .rev()
                        .fold(0usize, |n, b| n << 8 | usize::from(*b));
                    at += extra;
                }
                let len = len + 1;
                let bytes = input
                    .get(at..at + len)
                    .ok_or_else(|| anyhow::anyhow!("snappy: a literal cut short"))?;
                out.extend_from_slice(bytes);
                at += len;
            }
            kind => {
                let (len, offset, used) = match kind {
                    1 => {
                        let low = *input
                            .get(at)
                            .ok_or_else(|| anyhow::anyhow!("snappy: cut short"))?;
                        (
                            4 + usize::from((tag >> 2) & 7),
                            usize::from(tag >> 5) << 8 | usize::from(low),
                            1,
                        )
                    }
                    2 => {
                        let bytes = input
                            .get(at..at + 2)
                            .ok_or_else(|| anyhow::anyhow!("snappy: cut short"))?;
                        (
                            1 + usize::from(tag >> 2),
                            usize::from(u16::from_le_bytes([bytes[0], bytes[1]])),
                            2,
                        )
                    }
                    _ => {
                        let bytes = input
                            .get(at..at + 4)
                            .ok_or_else(|| anyhow::anyhow!("snappy: cut short"))?;
                        let offset = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                        (1 + usize::from(tag >> 2), offset as usize, 4)
                    }
                };
                at += used;
                if offset == 0 || offset > out.len() {
                    bail!("snappy: a copy from before the start");
                }
                let from = out.len() - offset;
                for i in 0..len {
                    let byte = out[from + i];
                    out.push(byte);
                }
            }
        }
        if out.len() > length {
            bail!("snappy: longer than it said");
        }
    }
    if out.len() != length {
        bail!("snappy: {} bytes where {length} were said", out.len());
    }
    Ok(out)
}

fn varint(input: &[u8]) -> Result<(usize, usize)> {
    let mut value = 0usize;
    for (i, byte) in input.iter().enumerate().take(5) {
        value |= usize::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok((value, i + 1));
        }
    }
    bail!("snappy: no length")
}

#[cfg(test)]
mod tests {
    use super::decompress;

    #[test]
    fn what_libsnappy_wrote() {
        // snappy_compress() of libsnappy 1.3.1, for these two texts
        let json = br#"{"teams":{"T0123":{"id":"T0123","name":"Test team","name":"Test team"}},"teams_again":"teams teams teams teams teams"}"#;
        let packed = b"\x76\x3c\x7b\x22\x74\x65\x61\x6d\x73\x22\x3a\x7b\x22\x54\x30\x31\x32\x33\x01\x09\x0c\x69\x64\x22\x3a\x0d\x0e\x14\x2c\x22\x6e\x61\x6d\x65\x01\x0f\x0c\x65\x73\x74\x20\x01\x2b\x4e\x13\x00\x08\x7d\x7d\x2c\x09\x47\x1c\x5f\x61\x67\x61\x69\x6e\x22\x3a\x09\x0e\x05\x30\x4a\x06\x00\x04\x22\x7d";
        assert_eq!(decompress(packed).unwrap(), json);
        let run = "a".repeat(154);
        assert_eq!(
            decompress(b"\x9a\x01\x00\x61\xfe\x01\x00\xfe\x01\x00\x62\x01\x00").unwrap(),
            run.as_bytes()
        );
    }

    #[test]
    fn a_long_literal_and_a_far_copy() {
        // a literal of 70 bytes (length in one extra byte), then 4 bytes copied from 70 back
        let text: Vec<u8> = (0..70u8).collect();
        let mut packed = vec![74, 60 << 2, 69];
        packed.extend_from_slice(&text);
        packed.extend_from_slice(&[(3 << 2) | 2, 70, 0]);
        let mut whole = text.clone();
        whole.extend_from_slice(&text[..4]);
        assert_eq!(decompress(&packed).unwrap(), whole);
    }

    #[test]
    fn broken_input_is_refused() {
        assert!(decompress(b"").is_err());
        assert!(decompress(b"\x05\x10ab").is_err());
        assert!(decompress(b"\x04\x01\x01").is_err());
        assert!(decompress(b"\x02\x04ab\x01").is_err());
    }
}
