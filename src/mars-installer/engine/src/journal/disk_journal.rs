use std::io;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;
use tokio::fs;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;

use super::EspWritten;
use super::JOURNAL_FORMAT;
use super::JournalRecord;
use super::Phase;
use super::StepName;
use crate::test_hooks;
use crate::units;

pub const JOURNAL_DIR: &str = "mars-install";
pub const SLOT_NAMES: [&str; 2] = ["journal-a.json", "journal-b.json"];
const HASH_HEX_LENGTH: usize = 64;

pub struct DiskJournal {
    esp_root: PathBuf,
    dir: PathBuf,
    sequence: u64,
    record: JournalRecord,
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("writing the install journal in {path}: {source}")]
    Write { path: String, source: io::Error },
    #[error("reading the install journal in {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("the NVRAM record is {bytes} bytes, more than the firmware is asked to keep")]
    NvramRecordTooLarge { bytes: usize },
    #[error("the NVRAM record read back differs from the one written")]
    NvramReadBackDiffers,
    #[error("the firmware's variable store: {0}")]
    Nvram(String),
    #[error("the NVRAM record can't be read: {0}")]
    NvramUnreadable(String),
    #[error("the NVRAM record is still there after it was deleted")]
    NvramNotDeleted,
}

#[derive(Serialize)]
struct SlotOut<'record> {
    sequence: u64,
    record: &'record JournalRecord,
}

#[derive(Deserialize)]
struct SlotIn {
    sequence: u64,
    record: JournalRecord,
}

impl DiskJournal {
    pub async fn create(esp_root: &Path, record: JournalRecord) -> Result<Self, JournalError> {
        let dir = esp_root.join(JOURNAL_DIR);
        fs::create_dir_all(&dir).await.map_err(write_error(&dir))?;
        sync_dir(esp_root).await.map_err(write_error(esp_root))?;
        let mut journal = Self {
            esp_root: esp_root.to_owned(),
            dir,
            sequence: 0,
            record,
        };
        journal.save().await?;
        Ok(journal)
    }

    pub async fn open(esp_root: &Path) -> Result<Option<Self>, JournalError> {
        let dir = esp_root.join(JOURNAL_DIR);
        let mut slots = [None, None];
        for (slot, name) in slots.iter_mut().zip(SLOT_NAMES) {
            let path = dir.join(name);
            *slot = match fs::read(&path).await {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(source) => {
                    return Err(JournalError::Read {
                        path: path.display().to_string(),
                        source,
                    });
                }
            };
        }
        let [a, b] = &slots;
        Ok(
            newest_valid([a.as_deref(), b.as_deref()]).map(|(sequence, record)| Self {
                esp_root: esp_root.to_owned(),
                dir,
                sequence,
                record,
            }),
        )
    }

    #[must_use]
    pub fn record(&self) -> &JournalRecord {
        &self.record
    }

    pub async fn set_phase(&mut self, phase: Phase) -> Result<(), JournalError> {
        self.record.phase = phase;
        self.save().await
    }

    pub async fn finish(&mut self, step: StepName, phase: Phase) -> Result<(), JournalError> {
        self.record.finished.push(step);
        self.record.phase = phase;
        self.save().await
    }

    pub async fn set_windows_esp(
        &mut self,
        written: Option<EspWritten>,
    ) -> Result<(), JournalError> {
        self.record.windows_esp = written;
        self.save().await
    }

    pub async fn replace_record(&mut self, record: JournalRecord) -> Result<(), JournalError> {
        self.record = record;
        self.save().await
    }

    pub async fn remove(self) -> Result<(), JournalError> {
        for name in SLOT_NAMES {
            let path = self.dir.join(name);
            match fs::remove_file(&path).await {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(write_error(&path)(error)),
            }
        }
        fs::remove_dir(&self.dir)
            .await
            .map_err(write_error(&self.dir))?;
        sync_dir(&self.esp_root)
            .await
            .map_err(write_error(&self.esp_root))
    }

    async fn save(&mut self) -> Result<(), JournalError> {
        let sequence = self.sequence + 1;
        let path = self.dir.join(slot_for(sequence));
        let bytes = encode(sequence, &self.record);
        let mut file = File::create(&path).await.map_err(write_error(&path))?;
        file.write_all(&bytes).await.map_err(write_error(&path))?;
        file.flush().await.map_err(write_error(&path))?;
        file.sync_all().await.map_err(write_error(&path))?;
        sync_dir(&self.dir).await.map_err(write_error(&self.dir))?;
        self.sequence = sequence;
        test_hooks::phase_written(self.record.phase).await;
        Ok(())
    }
}

#[must_use]
pub fn newest_valid(slots: [Option<&[u8]>; 2]) -> Option<(u64, JournalRecord)> {
    slots
        .into_iter()
        .flatten()
        .filter_map(decode)
        .max_by_key(|(sequence, _)| *sequence)
}

fn slot_for(sequence: u64) -> &'static str {
    if sequence.is_multiple_of(2) {
        SLOT_NAMES[1]
    } else {
        SLOT_NAMES[0]
    }
}

fn encode(sequence: u64, record: &JournalRecord) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&SlotOut { sequence, record })
        .expect("a journal record holds only strings, numbers, bools and lists of them");
    let hash = units::hex(&Sha256::digest(&bytes));
    bytes.push(b'\n');
    bytes.extend_from_slice(hash.as_bytes());
    bytes.push(b'\n');
    bytes
}

fn decode(bytes: &[u8]) -> Option<(u64, JournalRecord)> {
    let text = bytes.strip_suffix(b"\n")?;
    let split_at = text.len().checked_sub(HASH_HEX_LENGTH + 1)?;
    let (json, newline_and_hash) = text.split_at(split_at);
    let hash = newline_and_hash.strip_prefix(b"\n")?;
    if units::hex(&Sha256::digest(json)).as_bytes() != hash {
        return None;
    }
    let slot: SlotIn = serde_json::from_slice(json).ok()?;
    (slot.record.format == JOURNAL_FORMAT).then_some((slot.sequence, slot.record))
}

async fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir).await?.sync_all().await
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> JournalError {
    let path = path.display().to_string();
    move |source| JournalError::Write {
        path: path.clone(),
        source,
    }
}
