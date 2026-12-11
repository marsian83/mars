use sha2::Digest;
use sha2::Sha256;

const HASH_BYTES: usize = 8;

pub(crate) fn is_hash(text: &str) -> bool {
    text.len() == HASH_BYTES * 2
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn hash_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let start: [u8; HASH_BYTES] = std::array::from_fn(|index| digest[index]);
    format!("{:016x}", u64::from_be_bytes(start))
}
