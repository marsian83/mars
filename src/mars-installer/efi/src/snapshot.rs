use std::collections::BTreeMap;
use std::io;

use serde::Deserialize;
use serde::Serialize;

use crate::BootNumber;
use crate::LoadOption;
use crate::Variable;
use crate::VariableName;
use crate::VariableStore;
use crate::boot_number::encode_boot_numbers;
use crate::boot_number::parse_boot_numbers;

const BOOT_ORDER: &str = "BootOrder";
const BOOT_NEXT: &str = "BootNext";
const TIMEOUT: &str = "Timeout";
const U16_BYTES: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareSnapshot {
    pub entries: BTreeMap<BootNumber, Variable>,
    pub boot_order: Option<Variable>,
    pub boot_next: Option<Variable>,
    pub timeout: Option<Variable>,
}

#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("reading the firmware's variables: {0}")]
    Read(#[from] io::Error),
    #[error("{0} can't be read as the firmware defines it")]
    Malformed(&'static str),
}

impl FirmwareSnapshot {
    pub fn take(store: &dyn VariableStore) -> Result<Self, SnapshotError> {
        let mut entries = BTreeMap::new();
        for name in store.names()? {
            let Some(number) = BootNumber::of_variable(&name) else {
                continue;
            };
            if let Some(variable) = store.read(&name)? {
                entries.insert(number, variable);
            }
        }
        let snapshot = Self {
            entries,
            boot_order: store.read(&VariableName::global(BOOT_ORDER))?,
            boot_next: store.read(&VariableName::global(BOOT_NEXT))?,
            timeout: store.read(&VariableName::global(TIMEOUT))?,
        };
        snapshot.order()?;
        snapshot.next()?;
        snapshot.timeout_seconds()?;
        Ok(snapshot)
    }

    pub fn without_entry(&self, number: BootNumber) -> Result<Self, SnapshotError> {
        let mut entries = self.entries.clone();
        entries.remove(&number);
        let boot_order = match &self.boot_order {
            Some(variable) => {
                let kept: Vec<BootNumber> = self
                    .order()?
                    .into_iter()
                    .filter(|other| *other != number)
                    .collect();
                Some(Variable {
                    data: encode_boot_numbers(&kept),
                    ..variable.clone()
                })
            }
            None => None,
        };
        let boot_next = if self.next()? == Some(number) {
            None
        } else {
            self.boot_next.clone()
        };
        Ok(Self {
            entries,
            boot_order,
            boot_next,
            timeout: self.timeout.clone(),
        })
    }

    pub fn order(&self) -> Result<Vec<BootNumber>, SnapshotError> {
        self.boot_order.as_ref().map_or(Ok(Vec::new()), |variable| {
            parse_boot_numbers(&variable.data).map_err(|_| SnapshotError::Malformed(BOOT_ORDER))
        })
    }

    pub fn next(&self) -> Result<Option<BootNumber>, SnapshotError> {
        self.boot_next
            .as_ref()
            .map(|variable| {
                let raw: [u8; U16_BYTES] = variable
                    .data
                    .as_slice()
                    .try_into()
                    .map_err(|_| SnapshotError::Malformed(BOOT_NEXT))?;
                Ok(BootNumber(u16::from_le_bytes(raw)))
            })
            .transpose()
    }

    pub fn timeout_seconds(&self) -> Result<Option<u16>, SnapshotError> {
        self.timeout
            .as_ref()
            .map(|variable| {
                let raw: [u8; U16_BYTES] = variable
                    .data
                    .as_slice()
                    .try_into()
                    .map_err(|_| SnapshotError::Malformed(TIMEOUT))?;
                Ok(u16::from_le_bytes(raw))
            })
            .transpose()
    }

    #[must_use]
    pub fn option(&self, number: BootNumber) -> Option<LoadOption> {
        LoadOption::parse(&self.entries.get(&number)?.data).ok()
    }
}
