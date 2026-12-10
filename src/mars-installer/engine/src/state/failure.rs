use mars_install_proto::Failure;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Step;

use super::resume::Resume;
use crate::steps::StepError;

pub(super) fn failure_of(step: Option<Step>, error: StepError, resume: Resume) -> Failure {
    Failure {
        code: error.code,
        step,
        disk_effect: error.disk_effect,
        detail: error.detail,
        actions: resume.actions(),
    }
}

pub(super) fn step_failed(error: &StepError) -> RequestRefusal {
    RequestRefusal::StepFailed { error: error.code }
}
