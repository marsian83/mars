#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleStatus {
    Starting,
    Running,
    Observe,
    Off,
    Restarting,
}

impl ModuleStatus {
    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            ModuleStatus::Starting => "starting",
            ModuleStatus::Running => "running",
            ModuleStatus::Observe => "observe",
            ModuleStatus::Off => "off",
            ModuleStatus::Restarting => "restarting",
        }
    }
}
