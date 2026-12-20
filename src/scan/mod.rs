//! Disk scanners: a fast NTFS Master File Table reader and a parallel
//! directory walker used as a fallback (and for single folders).

pub mod mft;
pub mod walk;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::tree::Tree;

/// Counters shared between the scanning thread and the UI.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn add(&self, files: u64, bytes: u64) {
        self.files.fetch_add(files, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Read the NTFS Master File Table directly (needs administrator rights).
    Mft,
    /// Walk the directory tree with many threads.
    Walk,
}

pub struct ScanResult {
    pub tree: Tree,
    pub method: Method,
}

#[derive(Debug)]
pub enum ScanError {
    Cancelled,
    Io(std::io::Error),
}

impl From<std::io::Error> for ScanError {
    fn from(e: std::io::Error) -> Self {
        ScanError::Io(e)
    }
}

/// Scans `root`. When `root` is the root of an NTFS volume and the process can
/// open the raw volume, the MFT reader is used; otherwise the directory walker.
pub fn scan(root: &Path, progress: &Progress) -> Result<ScanResult, ScanError> {
    if let Some(volume) = volume_root(root) {
        match mft::scan_volume(&volume, root.to_path_buf(), progress) {
            Ok(tree) => return Ok(ScanResult { tree, method: Method::Mft }),
            Err(ScanError::Cancelled) => return Err(ScanError::Cancelled),
            Err(ScanError::Io(_)) => {
                // Not NTFS, no admin rights, or an unexpected layout: fall back.
                progress.files.store(0, Ordering::Relaxed);
                progress.bytes.store(0, Ordering::Relaxed);
            }
        }
    }
    let tree = walk::walk(root, progress)?;
    Ok(ScanResult { tree, method: Method::Walk })
}

/// Returns the raw volume device (`\\.\C:`) when `root` is a drive root such as `C:\`.
fn volume_root(root: &Path) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let s = root.to_string_lossy();
    let b = s.as_bytes();
    let is_drive_root = (b.len() == 2 || (b.len() == 3 && (b[2] == b'\\' || b[2] == b'/')))
        && b[0].is_ascii_alphabetic()
        && b[1] == b':';
    is_drive_root.then(|| PathBuf::from(format!(r"\\.\{}:", b[0] as char)))
}
