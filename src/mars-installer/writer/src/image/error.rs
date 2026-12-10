use std::io;

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("reading the image: {0}")]
    Read(#[source] io::Error),
    #[error("not a squashfs 4.0 image")]
    NotSquashfs,
    #[error("the squashfs is compressed with method {compressor}, not zstd")]
    NotZstd { compressor: u16 },
    #[error("the squashfs holds {inodes} inodes, not one file in the root directory")]
    NotOneFile { inodes: u32 },
    #[error("the squashfs superblock is inconsistent")]
    BadSuperblock,
    #[error("the squashfs inode table is damaged")]
    BadInodeTable,
    #[error("the squashfs inode table is empty")]
    EmptyInodeTable,
    #[error("the file's inode is cut short")]
    ShortInode,
    #[error("the first inode is not a regular file")]
    FirstInodeNotFile,
    #[error("the file ends in a fragment (build it with -no-fragments)")]
    EndsInFragment,
    #[error("the blocks start at byte {offset}, outside the data")]
    BlocksOutsideData { offset: u64 },
    #[error("the file is {bytes} bytes, not a multiple of 4096")]
    FileSizeUnaligned { bytes: u64 },
    #[error("the block list runs past the inode table")]
    BlockListTooLong,
    #[error("block {frame} lies outside the data")]
    BadBlock { frame: usize },
    #[error("stored block {frame} is not one whole block")]
    StoredBlockWrongSize { frame: usize },
    #[error("the image has no block checksums: it was not sealed")]
    Unsealed,
}
