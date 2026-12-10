use std::fmt;
use std::str::FromStr;

use serde::Deserialize;
use serde::Serialize;

use crate::Guid;
use crate::VariableName;

const PREFIX: &str = "Boot";
const DIGITS: usize = 4;
const ENTRY_BYTES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BootNumber(pub u16);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a boot option number: {0}")]
pub struct NotABootNumber(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a list of boot option numbers of odd length")]
pub struct OddLength;

impl BootNumber {
    #[must_use]
    pub fn variable_name(self) -> VariableName {
        VariableName::global(&format!("{PREFIX}{self}"))
    }

    #[must_use]
    pub fn of_variable(name: &VariableName) -> Option<Self> {
        if name.vendor != Guid::EFI_GLOBAL {
            return None;
        }
        name.name.strip_prefix(PREFIX)?.parse().ok()
    }
}

impl FromStr for BootNumber {
    type Err = NotABootNumber;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let upper_hex = text.len() == DIGITS
            && text
                .bytes()
                .all(|digit| digit.is_ascii_digit() || (b'A'..=b'F').contains(&digit));
        if !upper_hex {
            return Err(NotABootNumber(text.to_owned()));
        }
        u16::from_str_radix(text, 16)
            .map(Self)
            .map_err(|_| NotABootNumber(text.to_owned()))
    }
}

impl TryFrom<String> for BootNumber {
    type Error = NotABootNumber;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<BootNumber> for String {
    fn from(number: BootNumber) -> Self {
        number.to_string()
    }
}

impl fmt::Display for BootNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}", self.0)
    }
}

pub fn parse_boot_numbers(data: &[u8]) -> Result<Vec<BootNumber>, OddLength> {
    if !data.len().is_multiple_of(ENTRY_BYTES) {
        return Err(OddLength);
    }
    Ok(data
        .chunks_exact(ENTRY_BYTES)
        .map(|pair| BootNumber(u16::from_le_bytes([pair[0], pair[1]])))
        .collect())
}

#[must_use]
pub fn encode_boot_numbers(numbers: &[BootNumber]) -> Vec<u8> {
    numbers
        .iter()
        .flat_map(|number| number.0.to_le_bytes())
        .collect()
}
