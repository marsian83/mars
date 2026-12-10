mod check;
mod error;
mod file_hash;
mod idle_io;
mod manifest;
mod signature;

pub use check::MediumChecked;
pub use check::verify_medium;
pub use error::MediumError;
pub(crate) use file_hash::sha256_of;
pub use manifest::ListedFile;
pub use manifest::Manifest;
pub(crate) use manifest::is_listable;
pub(crate) use signature::check_signature;

pub const MANIFEST: &str = "mars-image/manifest";
pub const MANIFEST_SIGNATURE: &str = "mars-image/manifest.minisig";
