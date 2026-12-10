mod medium_check;

pub use medium_check::MediumFault;
pub use medium_check::MediumResult;
pub use medium_check::RESULT_FILE;
pub(crate) use medium_check::read_result;
pub(crate) use medium_check::result_when_written;
pub use medium_check::verify;
