pub(crate) const DIRECT_IO_ALIGN: usize = 4096;

pub(crate) struct AlignedBuffer {
    bytes: Vec<u8>,
    start: usize,
}

impl AlignedBuffer {
    pub(crate) fn zeroed(len: usize) -> Self {
        let bytes = vec![0; len + DIRECT_IO_ALIGN];
        let address = bytes.as_ptr().addr();
        let start = address.next_multiple_of(DIRECT_IO_ALIGN) - address;
        Self { bytes, start }
    }

    pub(crate) fn first_mut(&mut self, len: usize) -> &mut [u8] {
        &mut self.bytes[self.start..self.start + len]
    }
}
