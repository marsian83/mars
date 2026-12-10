use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::ErrorDetail;

#[derive(Debug, thiserror::Error)]
#[error("{code:?}: {disk_effect:?}")]
pub struct StepError {
    pub code: ErrorCode,
    pub disk_effect: DiskEffect,
    pub detail: Option<ErrorDetail>,
}
