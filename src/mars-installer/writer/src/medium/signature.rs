use minisign_verify::PublicKey;
use minisign_verify::Signature;

use super::MediumError;

const LEGACY_SIGNATURES: bool = false;

pub(crate) fn check_signature(
    manifest: &[u8],
    signature: &str,
    release_key: &str,
) -> Result<(), MediumError> {
    let release_key =
        PublicKey::from_base64(release_key.trim()).map_err(|_| MediumError::BadReleaseKey)?;
    let signature = Signature::decode(signature).map_err(|_| MediumError::BadSignature)?;
    release_key
        .verify(manifest, &signature, LEGACY_SIGNATURES)
        .map_err(|_| MediumError::BadSignature)
}
