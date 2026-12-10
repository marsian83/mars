use std::fmt;
use std::io;
use std::ptr;

use rustix::mm::Advice;
use rustix::rand::GetRandomFlags;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use zeroize::Zeroize;

pub const LOCKED_CAPACITY: usize = 4096;

#[repr(C, align(4096))]
struct Page([u8; LOCKED_CAPACITY]);

pub struct LockedBytes {
    page: Box<Page>,
    length: usize,
}

impl LockedBytes {
    pub fn empty() -> io::Result<Self> {
        let mut page = Box::new(Page([0; LOCKED_CAPACITY]));
        let start = ptr::from_mut(&mut page.0).cast();
        // SAFETY: start and LOCKED_CAPACITY cover exactly the page this Box owns, which is
        // page-aligned and page-sized, so locking it locks nothing that belongs to anyone else.
        unsafe {
            rustix::mm::mlock(start, LOCKED_CAPACITY)?;
            rustix::mm::madvise(start, LOCKED_CAPACITY, Advice::LinuxDontDump)?;
        }
        Ok(Self { page, length: 0 })
    }

    pub fn random(length: usize) -> io::Result<Self> {
        let mut bytes = Self::empty()?;
        let wanted = bytes.page.0.get_mut(..length).ok_or_else(too_long)?;
        let mut filled = 0;
        while filled < length {
            filled += rustix::rand::getrandom(&mut wanted[filled..], GetRandomFlags::empty())?;
        }
        bytes.length = length;
        Ok(bytes)
    }

    pub fn copy_of(secret: &[u8]) -> io::Result<Self> {
        let mut bytes = Self::empty()?;
        bytes
            .page
            .0
            .get_mut(..secret.len())
            .ok_or_else(too_long)?
            .copy_from_slice(secret);
        bytes.length = secret.len();
        Ok(bytes)
    }

    pub async fn read_from<R: AsyncRead + Unpin>(reader: &mut R) -> io::Result<Self> {
        let mut bytes = Self::empty()?;
        loop {
            let free = &mut bytes.page.0[bytes.length..];
            if free.is_empty() {
                return Err(too_long());
            }
            let read = reader.read(free).await?;
            if read == 0 {
                return Ok(bytes);
            }
            bytes.length += read;
        }
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.page.0[..self.length]
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.length
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    #[must_use]
    pub fn trimmed_end(&self) -> &[u8] {
        self.as_bytes().trim_ascii_end()
    }
}

impl Drop for LockedBytes {
    fn drop(&mut self) {
        self.page.0.zeroize();
        let start = ptr::from_mut(&mut self.page.0).cast();
        // SAFETY: the same page empty() locked, still owned by this value; unlocking a page that
        // was locked only for this value touches no other memory.
        let _harmless_once_zeroed = unsafe { rustix::mm::munlock(start, LOCKED_CAPACITY) };
    }
}

impl fmt::Debug for LockedBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} secret bytes>", self.length)
    }
}

fn too_long() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("a secret longer than {LOCKED_CAPACITY} bytes"),
    )
}
