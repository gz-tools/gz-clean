//! Parallel directory walker. Every directory is read on the rayon thread
//! pool; entries are collected in per-directory batches to keep lock
//! contention low.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use super::{Progress, ScanError};
use crate::tree::{RawEntry, Tree};

struct Shared<'a> {
    next_id: AtomicU32,
    entries: Mutex<Vec<(u32, RawEntry)>>,
    progress: &'a Progress,
}

pub fn walk(root: &Path, progress: &Progress) -> Result<Tree, ScanError> {
    let meta = fs::metadata(root)?;
    if !meta.is_dir() {
        return Err(ScanError::Io(std::io::Error::other("not a directory")));
    }
    let shared = Shared {
        next_id: AtomicU32::new(1),
        entries: Mutex::new(Vec::new()),
        progress,
    };
    rayon::scope(|s| visit(s, &shared, root.to_path_buf(), 0));
    if progress.cancelled() {
        return Err(ScanError::Cancelled);
    }
    let count = shared.next_id.load(Ordering::Relaxed) as usize;
    let mut raw: Vec<Option<RawEntry>> = vec![None; count];
    raw[0] = Some(RawEntry { parent: 0, name: String::new(), size: 0, is_dir: true });
    for (id, e) in shared.entries.into_inner().unwrap() {
        raw[id as usize] = Some(e);
    }
    Ok(Tree::build(raw, 0, root.to_path_buf()))
}

fn visit<'s>(scope: &rayon::Scope<'s>, shared: &'s Shared<'s>, dir: PathBuf, dir_id: u32) {
    if shared.progress.cancelled() {
        return;
    }
    let Ok(read) = fs::read_dir(&dir) else { return };
    let mut batch = Vec::new();
    let (mut files, mut bytes) = (0u64, 0u64);
    for entry in read.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if is_reparse_point(&meta) {
            continue;
        }
        let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
        let name = entry.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            batch.push((id, RawEntry { parent: dir_id, name, size: 0, is_dir: true }));
            let path = entry.path();
            scope.spawn(move |s| visit(s, shared, path, id));
        } else {
            let size = meta.len();
            files += 1;
            bytes += size;
            batch.push((id, RawEntry { parent: dir_id, name, size, is_dir: false }));
        }
    }
    shared.progress.add(files, bytes);
    shared.entries.lock().unwrap().extend(batch);
}

/// Junctions and mount points look like directories; following them would
/// count data twice (or loop forever).
#[cfg(windows)]
fn is_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_directory() {
        let dir = std::env::temp_dir().join(format!("gzclean-walk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/f1"), vec![0u8; 1000]).unwrap();
        fs::write(dir.join("a/f2"), vec![0u8; 500]).unwrap();
        fs::write(dir.join("f3"), vec![0u8; 2000]).unwrap();
        let p = Progress::default();
        let t = walk(&dir, &p).unwrap();
        assert_eq!(t.size(0), 3500);
        assert_eq!(t.files(0), 3);
        let names: Vec<&str> = t.children(0).map(|c| t.name(c)).collect();
        assert_eq!(names, ["f3", "a"]);
        let a = t.children(0).nth(1).unwrap();
        let b = t.children(a).next().unwrap();
        assert_eq!(t.path(b), dir.join("a").join("b"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
