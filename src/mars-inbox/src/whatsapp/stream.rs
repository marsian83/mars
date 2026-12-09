//! A message's file fetched straight to disk, and how far it can be trusted as it comes,
//! so a video plays before it is whole.
//!
//! WhatsApp checks a file whole: a MAC over all of it, at its end. A video or a voice
//! message may also carry a "streaming sidecar": a 10-byte HMAC for every 64 KiB window
//! of its encrypted form, each window starting with the 16 bytes before it (the first
//! with the starting block, the IV), so it carries the cipher's chaining. (Worked out
//! against WhatsApp's own videos, 2026-11-13: whatsapp-rust's uploads put the 16 bytes
//! after the window instead, which WhatsApp's don't match.) whatsapp-rust hands us the file decrypted, as it comes; encrypting
//! it again is the same bytes WhatsApp encrypted (the key and the starting block are the
//! message's), so each window is checked against the sidecar as soon as it is here. What
//! the shell is told it may play (`checked`) is only ever what has passed. A window that
//! doesn't match stops the fetch. The end, past the last whole window, is checked by the
//! whole-file MAC whatsapp-rust checks anyway.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use aes::Aes256;
use aes::cipher::{Block, BlockModeEncrypt, KeyIvInit};
use anyhow::Result;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use tokio::sync::watch;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::wacore::download::DownloadUtils;

const WINDOW: usize = 64 * 1024;
const OVERLAP: usize = 16;
const TAG: usize = 10;

/// How far a fetch has got: bytes written, and of those, checked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Got {
    pub written: u64,
    pub checked: u64,
}

/// The keys and the sidecar to check against.
#[derive(Clone)]
pub struct Sidecar {
    key: [u8; 32],
    iv: [u8; 16],
    mac_key: [u8; 32],
    tags: Vec<u8>,
}

impl Sidecar {
    pub fn new(media_key: &[u8], media_type: MediaType, tags: &[u8]) -> Option<Self> {
        if tags.is_empty() || !tags.len().is_multiple_of(TAG) {
            return None;
        }
        let (iv, key, mac_key) = DownloadUtils::get_media_keys(media_key, media_type).ok()?;
        Some(Self {
            key,
            iv,
            mac_key,
            tags: tags.to_vec(),
        })
    }
}

/// The checking under way: the file encrypted again, a window at a time.
struct Check {
    sidecar: Sidecar,
    cbc: cbc::Encryptor<Aes256>,
    /// What came that isn't a whole block yet.
    loose: Vec<u8>,
    /// The encrypted bytes from the start of the window being checked (its 16 bytes of
    /// what came before first).
    window: Vec<u8>,
    /// Which window that is.
    index: usize,
}

impl Check {
    fn new(sidecar: Sidecar) -> Self {
        let cbc = cbc::Encryptor::<Aes256>::new(&sidecar.key.into(), &sidecar.iv.into());
        let mut window = Vec::with_capacity(WINDOW + OVERLAP + 16);
        window.extend_from_slice(&sidecar.iv);
        Self {
            sidecar,
            cbc,
            loose: Vec::new(),
            window,
            index: 0,
        }
    }

    /// Takes what came; gives how far from the start is checked now (None: unchanged),
    /// or an error if a window isn't what was sent.
    fn take(&mut self, data: &[u8]) -> std::io::Result<Option<u64>> {
        self.loose.extend_from_slice(data);
        let whole = self.loose.len() / 16 * 16;
        if whole == 0 {
            return Ok(None);
        }
        let start = self.window.len();
        self.window.extend(self.loose.drain(..whole));
        // (window i is the encrypted bytes [i*64K - 16, (i+1)*64K): once checked, the
        // file is good up to (i+1)*64K)
        let (blocks, _) = Block::<Aes256>::slice_as_chunks_mut(&mut self.window[start..]);
        self.cbc.encrypt_blocks(blocks);
        let mut moved = None;
        while self.window.len() >= WINDOW + OVERLAP {
            let wanted = self
                .sidecar
                .tags
                .get(self.index * TAG..(self.index + 1) * TAG);
            let Some(wanted) = wanted else { break };
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.sidecar.mac_key)
                .expect("any key length");
            mac.update(&self.window[..WINDOW + OVERLAP]);
            if &mac.finalize().into_bytes()[..TAG] != wanted {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("part {} of it isn't what was sent", self.index + 1),
                ));
            }
            self.window.drain(..WINDOW);
            self.index += 1;
            moved = Some((self.index * WINDOW) as u64);
        }
        Ok(moved)
    }
}

/// A file being fetched into: written as it comes, and told (`Got`) as it goes.
pub struct Checked {
    file: File,
    got: Got,
    told: watch::Sender<Got>,
    sidecar: Option<Sidecar>,
    check: Option<Check>,
}

impl Checked {
    pub fn create(path: &Path, sidecar: Option<Sidecar>) -> Result<(Self, watch::Receiver<Got>)> {
        let (told, heard) = watch::channel(Got::default());
        let check = sidecar.clone().map(Check::new);
        Ok((
            Self {
                file: File::create(path)?,
                got: Got::default(),
                told,
                sidecar,
                check,
            },
            heard,
        ))
    }
}

impl Write for Checked {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(buf)?;
        self.got.written += n as u64;
        if let Some(check) = self.check.as_mut()
            && let Some(upto) = check.take(&buf[..n])?
        {
            // (the file on disk has it: the shell reads it from there)
            self.file.flush()?;
            self.got.checked = upto.min(self.got.written);
        }
        self.told.send_replace(self.got);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Checked {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = self.file.seek(to)?;
        if at != self.got.written {
            // a retry starts over: so does the checking
            self.got = Got {
                written: at,
                checked: 0,
            };
            self.check = if at == 0 {
                self.sidecar.clone().map(Check::new)
            } else {
                None
            };
            self.told.send_replace(self.got);
        }
        Ok(at)
    }
}

impl whatsapp_rust::download::DownloadWriter for Checked {
    fn truncate(&mut self, len: u64) -> std::io::Result<()> {
        self.file.set_len(len)?;
        self.got.written = self.got.written.min(len);
        self.got.checked = self.got.checked.min(len);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A video as WhatsApp sends one: its key, and its sidecar made the way theirs is.
    fn video(len: usize) -> (Vec<u8>, [u8; 32], Vec<u8>) {
        let plain: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        let key = [5u8; 32];
        let (iv, cipher_key, mac_key) =
            DownloadUtils::get_media_keys(&key, MediaType::Video).unwrap();
        let mut sealed = plain.clone();
        let pad = 16 - sealed.len() % 16;
        sealed.extend(std::iter::repeat_n(pad as u8, pad));
        let mut cbc = cbc::Encryptor::<Aes256>::new(&cipher_key.into(), &iv.into());
        let (blocks, _) = Block::<Aes256>::slice_as_chunks_mut(&mut sealed);
        cbc.encrypt_blocks(blocks);
        let mut stream = iv.to_vec();
        stream.extend_from_slice(&sealed);
        let mut tags = Vec::new();
        let mut at = 0;
        while at < stream.len() {
            let end = (at + WINDOW + OVERLAP).min(stream.len());
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&mac_key).unwrap();
            mac.update(&stream[at..end]);
            tags.extend_from_slice(&mac.finalize().into_bytes()[..TAG]);
            at += WINDOW;
        }
        (plain, key, tags)
    }

    #[test]
    fn checks_each_window_as_it_comes() {
        let (plain, key, tags) = video(300_000);
        let mut check = Check::new(Sidecar::new(&key, MediaType::Video, &tags).unwrap());
        let mut checked = 0;
        for piece in plain.chunks(7_001) {
            if let Some(upto) = check.take(piece).unwrap() {
                assert!(upto > checked);
                checked = upto;
            }
        }
        // four whole windows are in 300 000 bytes
        assert_eq!(checked, 4 * WINDOW as u64);
    }

    #[test]
    fn a_changed_byte_is_caught() {
        let (mut plain, key, tags) = video(200_000);
        plain[70_000] ^= 1;
        let mut check = Check::new(Sidecar::new(&key, MediaType::Video, &tags).unwrap());
        assert_eq!(check.take(&plain[..66_000]).unwrap(), Some(WINDOW as u64)); // (the first is good)
        assert!(check.take(&plain[66_000..]).is_err());
    }
}
