use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CutCase {
    pub(crate) name: String,
    pub(crate) tier: u8,
    pub(crate) case: String,
    pub(crate) at: CutPoint,
    pub(crate) firmware_boots: BootsAfterCut,
    #[serde(default)]
    pub(crate) unfinished: Option<ExpectedUnfinished>,
    #[serde(default)]
    pub(crate) act: Option<UnfinishedAction>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum CutPoint {
    Before { before: Step },
    Phase { phase: String },
    Progress { step: Step, at_percent: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BootsAfterCut {
    Previous,
    Mars,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExpectedUnfinished {
    pub(crate) stage: UnfinishedStage,
    pub(crate) offers: Vec<UnfinishedAction>,
}

impl CutPoint {
    pub(crate) fn hook_line(&self) -> Option<String> {
        match self {
            Self::Before { before } => Some(format!("before {}", wire_name(*before))),
            Self::Phase { phase } => Some(format!("phase {phase}")),
            Self::Progress { .. } => None,
        }
    }
}

fn wire_name(step: Step) -> String {
    serde_json::to_value(step)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .expect("a step serialises as its snake_case name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_cut_point_reads_from_its_own_keys() {
        let before: CutPoint = toml::from_str("before = \"partition\"").unwrap();
        assert_eq!(before.hook_line().as_deref(), Some("before partition"));
        let phase: CutPoint = toml::from_str("phase = \"entry_written\"").unwrap();
        assert_eq!(phase.hook_line().as_deref(), Some("phase entry_written"));
        let progress: CutPoint = toml::from_str("step = \"write_image\"\nat_percent = 50").unwrap();
        assert!(progress.hook_line().is_none());
    }
}
