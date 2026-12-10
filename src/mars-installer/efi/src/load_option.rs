use crate::DevicePath;
use crate::DevicePathFault;
use crate::ucs2;

const ACTIVE: u32 = 0x1;
const FIXED_BYTES: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOption {
    pub attributes: u32,
    description: Vec<u16>,
    pub device_path: DevicePath,
    pub optional_data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoadOptionFault {
    #[error("shorter than a load option's fixed fields")]
    TooShort,
    #[error("the description has no end")]
    Description,
    #[error("the device path list runs past the option")]
    PathPastEnd,
    #[error(transparent)]
    DevicePath(#[from] DevicePathFault),
}

impl LoadOption {
    pub fn parse(bytes: &[u8]) -> Result<Self, LoadOptionFault> {
        let (fixed, rest) = bytes
            .split_first_chunk::<FIXED_BYTES>()
            .ok_or(LoadOptionFault::TooShort)?;
        let attributes = u32::from_le_bytes([fixed[0], fixed[1], fixed[2], fixed[3]]);
        let path_bytes = usize::from(u16::from_le_bytes([fixed[4], fixed[5]]));
        let description = ucs2::until_nul(rest).ok_or(LoadOptionFault::Description)?;
        let after_description = &rest[(description.len() + 1) * 2..];
        let (path, optional_data) = after_description
            .split_at_checked(path_bytes)
            .ok_or(LoadOptionFault::PathPastEnd)?;
        Ok(Self {
            attributes,
            description,
            device_path: DevicePath::parse(path)?,
            optional_data: optional_data.to_vec(),
        })
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let path = self.device_path.to_bytes();
        let path_length =
            u16::try_from(path.len()).expect("a parsed device path list came from a u16 length");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&self.attributes.to_le_bytes());
        bytes.extend_from_slice(&path_length.to_le_bytes());
        bytes.extend_from_slice(&ucs2::with_nul(&self.description));
        bytes.extend_from_slice(&path);
        bytes.extend_from_slice(&self.optional_data);
        bytes
    }

    #[must_use]
    pub fn description(&self) -> String {
        String::from_utf16_lossy(&self.description)
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.attributes & ACTIVE != 0
    }
}
