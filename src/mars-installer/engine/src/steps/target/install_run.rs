#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRun {
    pub folder: String,
}

impl InstallRun {
    pub const LIVE: &str = "/run/mars-install";

    #[must_use]
    pub fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.folder)
    }
}
