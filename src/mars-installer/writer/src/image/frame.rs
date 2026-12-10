#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Compressed,
    Stored,
    Sparse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub index: usize,
    pub encoding: Encoding,
    pub source_offset: u64,
    pub source_bytes: usize,
    pub target_offset: u64,
    pub target_bytes: usize,
}
