use serde::Deserialize;
use serde::Serialize;

use crate::effect::UnfinishedAction;
use crate::scan::DiskId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfinishedInstall {
    pub disk: DiskId,
    pub model: String,
    pub stage: UnfinishedStage,
    pub offers: Vec<UnfinishedAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnfinishedStage {
    NothingChanged,
    ShrinkInterrupted,
    ShrunkOnly,
    Partial,
    Complete,
    UnreadableRecord,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_record_is_offered_to_be_forgotten() {
        let found = UnfinishedInstall {
            disk: DiskId("serial-A".to_owned()),
            model: "Disk A".to_owned(),
            stage: UnfinishedStage::UnreadableRecord,
            offers: vec![UnfinishedAction::Forget, UnfinishedAction::Leave],
        };
        let wire = serde_json::to_value(&found).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"disk": "serial-A", "model": "Disk A",
                               "stage": "unreadable_record", "offers": ["forget", "leave"]})
        );
        assert_eq!(
            serde_json::from_value::<UnfinishedInstall>(wire).unwrap(),
            found
        );
    }
}
