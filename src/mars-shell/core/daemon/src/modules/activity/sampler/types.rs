use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Levels {
    Read,
    Keep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    pub cpu_share: f64,
    pub memory_bytes: u64,
    pub gpu_share: f64,
    pub gpu_memory_bytes: u64,
    pub cpu_seconds: f64,
    pub gpu_busy_seconds: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChildKind {
    Account,
    Window { address: String },
    Process,
    Unit,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChildSample {
    pub id: String,
    pub kind: ChildKind,
    pub name: String,
    pub usage: Usage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RowSample {
    pub usage: Usage,
    pub children: Vec<ChildSample>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sample {
    pub rows: Vec<RowSample>,
    pub gpu_share: f64,
    pub gpu_memory_bytes: u64,
    pub elapsed: Duration,
}
