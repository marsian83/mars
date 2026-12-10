use std::fmt;
use std::str::FromStr;

use serde::Deserialize;
use serde::Serialize;

use crate::Guid;

const GUID_TEXT_LENGTH: usize = 36;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VariableName {
    pub name: String,
    pub vendor: Guid,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not an EFI variable name: {0}")]
pub struct NotAVariableName(pub String);

impl VariableName {
    #[must_use]
    pub fn global(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            vendor: Guid::EFI_GLOBAL,
        }
    }

    #[must_use]
    pub fn mars(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            vendor: Guid::MARS_VENDOR,
        }
    }
}

impl FromStr for VariableName {
    type Err = NotAVariableName;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let refuse = || NotAVariableName(text.to_owned());
        let split_at = text
            .len()
            .checked_sub(GUID_TEXT_LENGTH + 1)
            .filter(|at| *at > 0)
            .ok_or_else(refuse)?;
        let (name, dash_and_vendor) = text.split_at_checked(split_at).ok_or_else(refuse)?;
        let vendor_text = dash_and_vendor.strip_prefix('-').ok_or_else(refuse)?;
        let vendor = vendor_text.parse().map_err(|_| refuse())?;
        Ok(Self {
            name: name.to_owned(),
            vendor,
        })
    }
}

impl TryFrom<String> for VariableName {
    type Error = NotAVariableName;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<VariableName> for String {
    fn from(name: VariableName) -> Self {
        name.to_string()
    }
}

impl fmt::Display for VariableName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.name, self.vendor)
    }
}
