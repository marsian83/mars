use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;
use serde::Deserialize;
use serde::Serialize;

use super::InstallId;
use super::JournalError;
use super::Phase;
use crate::test_hooks;

pub const NVRAM_VARIABLE: &str = "MarsInstall";
const NVRAM_RECORD_LIMIT: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallMode {
    WholeDisk,
    Beside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    Keep,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NvramRecord {
    pub install_id: InstallId,
    pub disk_guid: String,
    pub mode: InstallMode,
    pub phase: Phase,
    #[serde(default)]
    pub shrink: Option<PlannedShrink>,
    #[serde(default)]
    pub partitions: Vec<RecordedPartition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub esp: Option<RecordedEsp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedEsp {
    pub partuuid: String,
    #[serde(rename = "loader")]
    pub loader_sha256: String,
    #[serde(rename = "conf")]
    pub conf_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedPartition {
    pub number: u32,
    pub partuuid: String,
    pub start_bytes: u64,
    pub size_bytes: u64,
}

impl From<&PlannedPartition> for RecordedPartition {
    fn from(planned: &PlannedPartition) -> Self {
        Self {
            number: planned.number,
            partuuid: planned.partuuid.clone(),
            start_bytes: planned.start_bytes,
            size_bytes: planned.size_bytes,
        }
    }
}

impl RecordedPartition {
    #[must_use]
    pub fn of_plan(plan: &PlanBody) -> Vec<Self> {
        plan.partitions.iter().map(Self::from).collect()
    }
}

impl NvramRecord {
    pub async fn write(&self, store: &dyn VariableStore) -> Result<(), JournalError> {
        let data = serde_json::to_vec(self).expect("an NVRAM record holds only strings");
        if data.len() > NVRAM_RECORD_LIMIT {
            return Err(JournalError::NvramRecordTooLarge { bytes: data.len() });
        }
        let name = VariableName::mars(NVRAM_VARIABLE);
        let written = Variable::stored(data);
        store
            .write(&name, &written)
            .map_err(|error| nvram_error(&error))?;
        match store.read(&name).map_err(|error| nvram_error(&error))? {
            Some(read_back) if read_back == written => {
                test_hooks::phase_written(self.phase).await;
                Ok(())
            }
            _ => Err(JournalError::NvramReadBackDiffers),
        }
    }

    pub fn read(store: &dyn VariableStore) -> Result<Option<Self>, JournalError> {
        let Some(variable) = store
            .read(&VariableName::mars(NVRAM_VARIABLE))
            .map_err(|error| nvram_error(&error))?
        else {
            return Ok(None);
        };
        serde_json::from_slice(&variable.data)
            .map(Some)
            .map_err(|error| JournalError::NvramUnreadable(error.to_string()))
    }

    pub fn forget(
        store: &dyn VariableStore,
        install_id: &InstallId,
        unreadable: Unreadable,
    ) -> Result<(), JournalError> {
        let ours = match Self::read(store) {
            Ok(Some(record)) => record.install_id == *install_id,
            Ok(None) => false,
            Err(JournalError::NvramUnreadable(_)) => unreadable == Unreadable::Delete,
            Err(error) => return Err(error),
        };
        if ours {
            delete_and_check(store)
        } else {
            Ok(())
        }
    }

    pub fn forget_unreadable(store: &dyn VariableStore) -> Result<(), JournalError> {
        match Self::read(store) {
            Err(JournalError::NvramUnreadable(_)) => delete_and_check(store),
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn delete_and_check(store: &dyn VariableStore) -> Result<(), JournalError> {
    store
        .delete(&VariableName::mars(NVRAM_VARIABLE))
        .map_err(|error| nvram_error(&error))?;
    match NvramRecord::read(store) {
        Ok(None) => Ok(()),
        Ok(Some(_)) | Err(JournalError::NvramUnreadable(_)) => Err(JournalError::NvramNotDeleted),
        Err(error) => Err(error),
    }
}

fn nvram_error(error: &std::io::Error) -> JournalError {
    JournalError::Nvram(error.to_string())
}
