//! Copies of a file that are kept each time it is saved.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// More than this many, or this much, and the oldest ones go.
const MOST: usize = 50;
const MOST_BYTES: u64 = 200 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub path: PathBuf,
    pub saved: SystemTime,
    pub size: u64,
}

impl Version {
    /// When it was saved, in the time of this place.
    pub fn time(&self) -> String {
        let time: chrono::DateTime<chrono::Local> = self.saved.into();
        time.format("%b %-d, %Y  %H:%M:%S").to_string()
    }
}

/// The folder with the versions of a file.
fn folder(root: &Path, file: &Path) -> PathBuf {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    // The name has to stay the same for the same file.
    let hash = file
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    root.join(format!("{hash:016x}"))
}

pub(crate) fn private_folder(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// All versions of a file, the newest first.
pub fn list(root: &Path, file: &Path) -> Vec<Version> {
    let entries = std::fs::read_dir(folder(root, file));
    let entries = entries.into_iter().flatten().flatten();
    let mut out: Vec<Version> = entries
        .filter_map(|e| {
            let about = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            let name = e.file_name();
            let millis = name.to_str()?.split('.').next()?.parse().ok()?;
            Some(Version {
                path: e.path(),
                saved: SystemTime::UNIX_EPOCH + Duration::from_millis(millis),
                size: about.len(),
            })
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v.saved));
    out
}

/// Keeps a copy of a file as it is now, unless the newest one is the same or younger than `pause`.
pub fn keep(root: &Path, file: &Path, pause: Duration) -> std::io::Result<()> {
    let old = list(root, file);
    let bytes = std::fs::read(file)?;
    if let Some(newest) = old.first() {
        let recent = newest.saved.elapsed().is_ok_and(|age| age < pause);
        let same = newest.size == bytes.len() as u64
            && std::fs::read(&newest.path).is_ok_and(|b| b == bytes);
        if recent || same {
            return Ok(());
        }
    }
    let dir = folder(root, file);
    private_folder(&dir)?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.map_or(0, |d| d.as_millis());
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("docx");
    std::fs::write(dir.join(format!("{now}.{ext}")), &bytes)?;
    let mut total = 0;
    for (n, version) in list(root, file).iter().enumerate() {
        total += version.size;
        if n > 0 && (n >= MOST || total > MOST_BYTES) {
            let _ = std::fs::remove_file(&version.path);
        }
    }
    Ok(())
}

pub fn forget(root: &Path, file: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder(root, file)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
