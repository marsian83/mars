pub const SWAP_HEADER_BYTES: usize = 4096;
const SIGNATURE_BYTES: usize = 10;
const HIBERNATED: [&[u8]; 4] = [b"S1SUSPEND", b"S2SUSPEND", b"ULSUSPEND", b"LINHIB0001"];

#[must_use]
pub fn swap_holds_an_image(header: &[u8]) -> bool {
    let Some(signature) = header
        .get(..SWAP_HEADER_BYTES)
        .and_then(|page| page.get(SWAP_HEADER_BYTES - SIGNATURE_BYTES..))
    else {
        return false;
    };
    HIBERNATED.iter().any(|mark| signature.starts_with(mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(signature: &[u8]) -> Vec<u8> {
        let mut page = vec![0; SWAP_HEADER_BYTES];
        page[SWAP_HEADER_BYTES - SIGNATURE_BYTES..][..signature.len()].copy_from_slice(signature);
        page
    }

    #[test]
    fn only_a_suspend_signature_means_an_image_is_waiting() {
        assert!(swap_holds_an_image(&header(b"S1SUSPEND")));
        assert!(swap_holds_an_image(&header(b"LINHIB0001")));
        assert!(!swap_holds_an_image(&header(b"SWAPSPACE2")));
        assert!(!swap_holds_an_image(&header(b"")));
        assert!(!swap_holds_an_image(b"S1SUSPEND"));
    }
}
