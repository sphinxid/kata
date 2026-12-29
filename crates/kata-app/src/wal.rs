use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crc32fast::Hasher;
use kata_model::{DocOp, Document, ModelError, Selection};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use kata_ooxml::atomic_write_file;

const WAL_MAGIC: &[u8; 8] = b"KATAWAL1";

#[derive(Debug, Error)]
pub enum WalError {
    #[error("WAL I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("WAL serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("WAL replay model error: {0}")]
    Model(#[from] ModelError),
    #[error("invalid WAL header magic")]
    InvalidMagic,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WalRecord {
    pub ops: Vec<DocOp>,
    pub selection_after: Selection,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct WalReplayReport {
    pub replayed_records: usize,
    pub discarded_torn_tail: bool,
}

/// Append-only CRC32-checksummed Write-Ahead Log for zero-data-loss crash recovery (`TC-REC-001`, `TC-REC-002`).
pub struct WalJournal {
    path: PathBuf,
    file: File,
}

impl WalJournal {
    pub fn open_or_create(path: impl AsRef<Path>) -> Result<Self, WalError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let exists = path.exists() && std::fs::metadata(&path)?.len() >= WAL_MAGIC.len() as u64;
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)?;
        if !exists {
            file.write_all(WAL_MAGIC)?;
            file.sync_all()?;
        }
        Ok(Self { path, file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&mut self, ops: &[DocOp], selection_after: Selection) -> Result<(), WalError> {
        let rec = WalRecord {
            ops: ops.to_vec(),
            selection_after,
        };
        let payload = serde_json::to_vec(&rec)?;
        let len = payload.len() as u32;
        let mut crc = Hasher::new();
        crc.update(&payload);
        let checksum = crc.finalize();

        let mut frame = Vec::with_capacity(8 + payload.len());
        frame.extend_from_slice(&len.to_le_bytes());
        frame.extend_from_slice(&checksum.to_le_bytes());
        frame.extend_from_slice(&payload);
        self.file.write_all(&frame)?;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), WalError> {
        self.file.flush()?;
        self.file.sync_all()?;
        Ok(())
    }

    pub fn remove(self) -> Result<(), WalError> {
        drop(self.file);
        if self.path.exists() {
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }

    /// Replays all CRC32-valid records onto `doc`, gracefully discarding any truncated/corrupt tail record.
    pub fn replay(path: &Path, doc: &mut Document) -> Result<WalReplayReport, WalError> {
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        if bytes.len() < WAL_MAGIC.len() || &bytes[..WAL_MAGIC.len()] != WAL_MAGIC {
            return Err(WalError::InvalidMagic);
        }

        let mut report = WalReplayReport::default();
        let mut cursor = WAL_MAGIC.len();

        while cursor < bytes.len() {
            if cursor + 8 > bytes.len() {
                report.discarded_torn_tail = true;
                break;
            }
            let len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
            let expected_crc =
                u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap());
            cursor += 8;

            if cursor.saturating_add(len) > bytes.len() {
                report.discarded_torn_tail = true;
                break;
            }
            let payload = &bytes[cursor..cursor + len];
            cursor += len;

            let mut crc = Hasher::new();
            crc.update(payload);
            if crc.finalize() != expected_crc {
                report.discarded_torn_tail = true;
                break;
            }

            let Ok(rec) = serde_json::from_slice::<WalRecord>(payload) else {
                report.discarded_torn_tail = true;
                break;
            };
            doc.replay_transaction_ops(&rec.ops, rec.selection_after)?;
            report.replayed_records += 1;
        }

        Ok(report)
    }
}
