//! Keeps unsaved work on disk while the desktop app runs and brings it back after a crash.
//!
//! Each running app owns a folder below `recovery/`. It holds a snapshot of the document, taken at
//! the first unsaved edit, and a journal of every edit after that. The folder is removed when the
//! work is saved or discarded, so a folder that nobody holds the lock of belongs to a crash.
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kata_model::{Document, UndoStack};
use kata_ui::{AppController, LostRequest, LostWork, SessionKeeper};
use serde::{Deserialize, Serialize};

use crate::wal::{WalError, WalJournal, atomic_write_file};

const SNAPSHOT: &str = "snapshot.json";
const JOURNAL: &str = "journal.wal";
const LOCK: &str = "lock";
/// How much work a power failure may cost. A crash of the app alone loses nothing.
const SYNC_INTERVAL: Duration = Duration::from_secs(1);

/// A folder this new may belong to an app that is just starting and has not locked it yet.
const STARTUP_TIME: Duration = Duration::from_secs(60);

/// The document without its bulky binary parts, which are stored as files of their own.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    original: Option<PathBuf>,
    doc: Document,
    media: BTreeMap<String, String>,
    parts: BTreeMap<String, String>,
}

/// `None` when the system does not say where the user's files belong. Unsaved work is then not
/// written anywhere, because a shared temporary folder could expose it.
pub fn default_recovery_dir() -> Option<PathBuf> {
    kata_layout::kata_data_dir().map(|dir| dir.join("recovery"))
}

pub struct RecoverySession {
    dir: PathBuf,
    _lock: File,
    journal: Option<WalJournal>,
    generation: u64,
    last_sync: Instant,
    unsynced: bool,
    /// Work of a crashed session, deleted once this session has a copy of it.
    adopted: Option<Abandoned>,
    failed: bool,
}

/// Unsaved work left behind by a crash.
pub struct Abandoned {
    dir: PathBuf,
    _lock: File,
}

fn lock(dir: &Path) -> std::io::Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// When the work in a folder was last changed, if there is any.
fn last_change(dir: &Path) -> Option<std::time::SystemTime> {
    let modified = |name: &str| dir.join(name).metadata().ok()?.modified().ok();
    let snapshot = modified(SNAPSHOT)?;
    Some(modified(JOURNAL).map_or(snapshot, |journal| journal.max(snapshot)))
}

/// Sessions that ended without saving or discarding their work, newest first. Folders of sessions
/// that had nothing unsaved when they crashed are removed.
pub fn find_abandoned(root: &Path) -> Vec<Abandoned> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for dir in entries.flatten().map(|entry| entry.path()) {
        if dir.extension().is_some() || !dir.join(LOCK).exists() {
            continue;
        }
        let Ok(Some(lock)) = lock(&dir) else {
            continue;
        };
        let modified = |name: &str| dir.join(name).metadata().ok()?.modified().ok();
        if let Some(changed) = last_change(&dir) {
            found.push((changed, Abandoned { dir, _lock: lock }));
        } else if modified(LOCK)
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > STARTUP_TIME)
        {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    found.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
    found.into_iter().map(|(_, a)| a).collect()
}

impl Abandoned {
    /// File the lost work belonged to; `None` for a document that was never saved.
    pub fn original(&self) -> Option<PathBuf> {
        #[derive(Deserialize)]
        struct Header {
            original: Option<PathBuf>,
        }
        let file = File::open(self.dir.join(SNAPSHOT)).ok()?;
        let header: Header = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
        header.original
    }

    pub fn load(&self) -> Result<(Document, Option<PathBuf>), WalError> {
        let snapshot: Snapshot = serde_json::from_slice(&std::fs::read(self.dir.join(SNAPSHOT))?)?;
        let mut doc = snapshot.doc;
        for (id, file) in &snapshot.media {
            doc.media
                .insert(id.clone(), std::fs::read(self.dir.join(file))?);
        }
        for (id, file) in &snapshot.parts {
            let bytes = std::fs::read(self.dir.join(file))?;
            doc.passthrough.untouched_parts.insert(id.clone(), bytes);
        }
        let journal = self.dir.join(JOURNAL);
        if journal.exists() {
            WalJournal::replay(&journal, &mut doc)?;
        }
        doc.check_invariants()?;
        Ok((doc, snapshot.original))
    }

    fn delete(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }

    /// Keeps unreadable data for support without offering it again.
    pub fn set_aside(self) {
        let Self { dir, _lock: lock } = self;
        // Windows does not rename a folder with an open file in it.
        drop(lock);
        let _ = std::fs::rename(&dir, dir.with_extension("damaged"));
    }
}

impl RecoverySession {
    pub fn start(root: &Path) -> std::io::Result<Self> {
        create_private_dir(root)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = root.join(format!("{}-{stamp}", std::process::id()));
        create_private_dir(&dir)?;
        let lock = lock(&dir)?.ok_or(std::io::ErrorKind::WouldBlock)?;
        Ok(Self {
            dir,
            _lock: lock,
            journal: None,
            generation: 0,
            last_sync: Instant::now(),
            unsynced: false,
            adopted: None,
            failed: false,
        })
    }

    /// Continues the work of a crashed session, which is kept until this one has its own copy.
    pub fn adopt(&mut self, abandoned: Abandoned) {
        self.adopted = Some(abandoned);
    }

    fn write_snapshot(&mut self, ctrl: &mut AppController) -> Result<(), WalError> {
        self.discard();
        // The binary parts and the history are left out of the copy without cloning them.
        let doc = &mut ctrl.doc;
        let media = std::mem::take(&mut doc.media);
        let parts = std::mem::take(&mut doc.passthrough.untouched_parts);
        let history: UndoStack = std::mem::take(&mut doc.undo_stack);
        let copy = doc.clone();
        doc.media = media;
        doc.passthrough.untouched_parts = parts;
        doc.undo_stack = history;

        let store = |prefix: &str, items: &BTreeMap<String, Vec<u8>>| {
            let mut names = BTreeMap::new();
            for (n, (id, bytes)) in items.iter().enumerate() {
                let file = format!("{prefix}{n}.bin");
                std::fs::write(self.dir.join(&file), bytes)?;
                names.insert(id.clone(), file);
            }
            Ok::<_, std::io::Error>(names)
        };
        let snapshot = Snapshot {
            original: ctrl.current_file.clone(),
            media: store("media", &doc.media)?,
            parts: store("part", &doc.passthrough.untouched_parts)?,
            doc: copy,
        };
        self.journal = Some(WalJournal::open_or_create(self.dir.join(JOURNAL))?);
        // Written last: without it the folder is not considered at all.
        atomic_write_file(&self.dir.join(SNAPSHOT), &serde_json::to_vec(&snapshot)?)?;
        if let Some(old) = self.adopted.take() {
            old.delete();
        }
        Ok(())
    }

    fn discard(&mut self) {
        self.journal = None;
        self.unsynced = false;
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if entry.file_name() != LOCK {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn try_sync(&mut self, ctrl: &mut AppController) -> Result<(), WalError> {
        let records = ctrl.drain_wal_records();
        let other_document = self.generation != ctrl.document_generation;
        self.generation = ctrl.document_generation;
        if !ctrl.dirty_since_save {
            if self.journal.is_some() {
                self.discard();
            }
            if let Some(old) = self.adopted.take() {
                old.delete();
            }
            return Ok(());
        }
        if self.adopted.is_some()
            || other_document
            || (self.journal.is_none() && !records.is_empty())
        {
            return self.write_snapshot(ctrl);
        }
        if let Some(journal) = self.journal.as_mut() {
            for (ops, selection) in &records {
                journal.append(ops, *selection)?;
                self.unsynced = true;
            }
            if self.unsynced && self.last_sync.elapsed() >= SYNC_INTERVAL {
                journal.flush()?;
                self.unsynced = false;
                self.last_sync = Instant::now();
            }
        }
        Ok(())
    }
}

impl RecoverySession {
    /// Does what was chosen in the list of unsaved documents.
    fn answer(&mut self, ctrl: &mut AppController, request: &LostRequest) {
        let (LostRequest::Recover(dir) | LostRequest::Delete(dir)) = request;
        let gone = "Another window has this work open, or it is no longer there";
        let Ok(Some(lock)) = lock(dir) else {
            ctrl.status_message = Some(gone.into());
            return;
        };
        let work = Abandoned {
            dir: dir.clone(),
            _lock: lock,
        };
        if matches!(request, LostRequest::Delete(_)) {
            work.delete();
            return;
        }
        match work.load() {
            Ok((doc, original)) => {
                ctrl.lost_work.retain(|w| w.folder != work.dir);
                ctrl.restore_recovered(doc, original);
                self.adopt(work);
            }
            Err(e) => ctrl.status_message = Some(format!("This work cannot be recovered: {e}")),
        }
    }
}

impl SessionKeeper for RecoverySession {
    fn sync(&mut self, ctrl: &mut AppController) {
        if let Some(request) = ctrl.lost_request.take() {
            self.answer(ctrl, &request);
        }
        if self.failed {
            // Keep the journal from growing in memory.
            let _ = ctrl.drain_wal_records();
        } else if let Err(e) = self.try_sync(ctrl) {
            self.failed = true;
            tracing::warn!("crash recovery stopped: {e}");
            ctrl.status_message = Some(format!("Crash recovery is off: {e}"));
        }
    }

    fn finish(&mut self) {
        if let Some(old) = self.adopted.take() {
            old.delete();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Documents can be confidential, so other users must not read their recovery copies.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Starts recovery for a freshly created controller and, after a crash, restores the unsaved work
/// if it belongs to the file being opened or if no file was asked for.
pub fn attach_recovery(ctrl: &mut AppController, root: &Path) -> Option<RecoverySession> {
    let mut session = match RecoverySession::start(root) {
        Ok(session) => session,
        Err(e) => {
            tracing::warn!("crash recovery unavailable: {e}");
            return None;
        }
    };
    let same_file = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    let mut restored = false;
    for abandoned in find_abandoned(root) {
        let wanted = !restored
            && ctrl.current_file.as_ref().is_none_or(|open| {
                abandoned
                    .original()
                    .is_some_and(|lost| same_file(open, &lost))
            });
        if !wanted {
            ctrl.lost_work.push(LostWork {
                original: abandoned.original(),
                changed: last_change(&abandoned.dir).unwrap_or(std::time::UNIX_EPOCH),
                folder: abandoned.dir,
            });
            if !restored {
                ctrl.status_message = Some(
                    "Unsaved work from a crash is waiting: File > Info > Recover Unsaved".into(),
                );
            }
            continue;
        }
        match abandoned.load() {
            Ok((doc, original)) => {
                ctrl.restore_recovered(doc, original);
                session.adopt(abandoned);
                session.sync(ctrl);
                restored = true;
            }
            Err(e) => {
                tracing::warn!("unsaved work could not be recovered: {e}");
                abandoned.set_aside();
            }
        }
    }
    Some(session)
}

/// Protects each document of the app in a folder of its own. Work of a crash comes back in the
/// first window.
pub fn keepers(root: PathBuf) -> kata_ui::KeeperMaker {
    let mut first = true;
    Box::new(move |ctrl| {
        let session = if std::mem::take(&mut first) {
            attach_recovery(ctrl, &root)
        } else {
            RecoverySession::start(&root).ok()
        };
        session.map(|s| Box::new(s) as Box<dyn SessionKeeper>)
    })
}
