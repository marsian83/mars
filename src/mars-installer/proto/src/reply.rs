use serde::Deserialize;
use serde::Serialize;

use crate::failure::ErrorCode;
use crate::install_state::Need;
use crate::scan::Refusal;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum RequestRefusal {
    BadMessage,
    HelloFirst,
    UnknownRole { role: String },
    ProtoMismatch { engine: u32 },
    NotController,
    WrongState,
    Busy,
    DiskGone,
    DiskChanged,
    CantRead,
    DiskRefused { why: Refusal },
    StalePlan,
    DigestMismatch,
    TypedWordWrong,
    BitlockerAckMissing,
    BitlockerAckNotAsked,
    AnswerRejected { problems: Vec<AnswerProblem> },
    AnswersMissing { needs: Vec<Need> },
    NotOffered,
    StepFailed { error: ErrorCode },
    WrongSecret,
    MarsHibernated,
    MediumUnchecked,
    MediumFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerProblem {
    Empty,
    TooLong,
    BadFirstCharacter,
    BadCharacter,
    ControlCharacter,
    Reserved,
    HyphenAtEdge,
    EmptyLabel,
    LabelTooLong,
    UnknownLayout,
    UnknownKeymap,
    UnknownLocale,
    UnknownZone,
    UnknownTheme,
    Mismatch,
    Weak,
    Untypable,
    KeyboardFirst,
    UserFirst,
    UnknownVersion,
    NoDevice,
    NoKeys,
    TooManyKeys,
    KeyCodeOutOfRange,
    ModifierLast,
    KeyBeforeLast,
    NotConnected,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_codes_with_their_parameters_beside_them() {
        let refusal = RequestRefusal::AnswerRejected {
            problems: vec![AnswerProblem::Reserved, AnswerProblem::TooLong],
        };
        assert_eq!(
            serde_json::to_value(&refusal).unwrap(),
            serde_json::json!({"code": "answer_rejected", "problems": ["reserved", "too_long"]})
        );
        let wire = serde_json::json!({"code": "disk_refused", "why": {"code": "bitlocker", "device": "/dev/nvme0n1p3"}});
        let refusal: RequestRefusal = serde_json::from_value(wire).unwrap();
        assert_eq!(
            refusal,
            RequestRefusal::DiskRefused {
                why: Refusal::Bitlocker {
                    device: "/dev/nvme0n1p3".to_owned()
                }
            }
        );
    }
}
