use crate::Guid;
use crate::LoadOption;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OurEntry {
    pub esp_partuuid: Guid,
    pub loader_path: String,
    pub label: String,
}

impl OurEntry {
    #[must_use]
    pub fn starts_our_loader(&self, option: &LoadOption) -> bool {
        option.device_path.loader().is_some_and(|loader| {
            loader.partition.partition_guid == Some(self.esp_partuuid)
                && loader.path.eq_ignore_ascii_case(&self.loader_path)
        })
    }

    #[must_use]
    pub fn is_ours(&self, option: &LoadOption) -> bool {
        option.description() == self.label && self.starts_our_loader(option)
    }
}
