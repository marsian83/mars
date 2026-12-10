use std::time::Duration;

use crate::runner::ToolCall;

const SFDISK: &str = "/usr/bin/sfdisk";
const RELABEL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootName {
    Installing,
    Finished,
}

impl RootName {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Installing => "mars-installing",
            Self::Finished => "mars-root",
        }
    }

    #[must_use]
    pub fn of(partition_name: &str) -> Option<Self> {
        [Self::Installing, Self::Finished]
            .into_iter()
            .find(|name| name.as_str() == partition_name)
    }

    #[must_use]
    pub fn relabel(self, disk_path: &str, partition_number: u32) -> ToolCall<'static> {
        let number = partition_number.to_string();
        ToolCall::write(
            SFDISK,
            &[
                "--lock=yes",
                "--part-label",
                disk_path,
                &number,
                self.as_str(),
            ],
            RELABEL_TIMEOUT,
        )
    }
}
