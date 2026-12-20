//! Duplicate file finder: files are grouped by size, then by a quick hash of
//! their first and last 64 KB, and finally by a full BLAKE3 hash.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use rayon::prelude::*;

#[derive(Default)]
pub struct Progress {
    /// 0 = listing files, 1 = comparing.
    pub phase: AtomicU64,
    pub found: AtomicU64,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub size: u64,
    pub files: Vec<FileInfo>,
}

impl Group {
    /// Space freed by keeping one copy.
    pub fn wasted(&self) -> u64 {
        self.size * (self.files.len() as u64 - 1)
    }
}

/// Folder names never searched: deleting duplicates there can break
/// programs or Windows.
const SKIP_DIRS: [&str; 10] = [
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "$recycle.bin",
    "system volume information",
    "node_modules",
    ".git",
    "windowsapps",
];

fn collect(root: &Path, min_size: u64, progress: &Progress) -> Vec<FileInfo> {
    let out = Mutex::new(Vec::new());
    fn visit<'s>(s: &rayon::Scope<'s>, dir: PathBuf, min: u64, p: &'s Progress, out: &'s Mutex<Vec<FileInfo>>) {
        if p.cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let mut local = Vec::new();
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if !SKIP_DIRS.contains(&name.as_str()) {
                    let path = e.path();
                    s.spawn(move |s| visit(s, path, min, p, out));
                }
            } else if let Ok(m) = e.metadata() {
                if m.len() >= min {
                    let modified = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    local.push(FileInfo { path: e.path(), size: m.len(), modified });
                }
            }
        }
        p.found.fetch_add(local.len() as u64, Ordering::Relaxed);
        out.lock().unwrap().extend(local);
    }
    rayon::scope(|s| visit(s, root.to_path_buf(), min_size.max(1), progress, &out));
    out.into_inner().unwrap()
}

const SAMPLE: u64 = 64 * 1024;

fn quick_hash(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut f = File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; SAMPLE.min(size) as usize];
    f.read_exact(&mut buf).ok()?;
    h.update(&buf);
    if size > SAMPLE * 2 {
        f.seek(SeekFrom::End(-(SAMPLE as i64))).ok()?;
        f.read_exact(&mut buf).ok()?;
        h.update(&buf);
    }
    Some(*h.finalize().as_bytes())
}

fn full_hash(path: &Path, cancel: &AtomicBool) -> Option<[u8; 32]> {
    let mut f = File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(*h.finalize().as_bytes())
}

/// Splits candidate groups by a hash function, keeping groups of 2 or more.
fn refine(
    groups: Vec<Vec<FileInfo>>,
    hash: impl Fn(&FileInfo) -> Option<[u8; 32]> + Sync,
    progress: &Progress,
) -> Vec<Vec<FileInfo>> {
    groups
        .into_par_iter()
        .flat_map_iter(|group| {
            let mut by_hash: HashMap<[u8; 32], Vec<FileInfo>> = HashMap::new();
            for f in group {
                if let Some(h) = hash(&f) {
                    by_hash.entry(h).or_default().push(f);
                }
                progress.done.fetch_add(1, Ordering::Relaxed);
            }
            by_hash.into_values().filter(|g| g.len() > 1)
        })
        .collect()
}

/// "photo (1).jpg", "photo - copia.jpg", "Copy of photo.jpg"...
fn looks_like_copy(path: &Path) -> bool {
    let name = path.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["copy", "copia", "kopie", "copie", "cópia"].iter().any(|w| name.contains(w))
        || (name.ends_with(')') && name.rfind('(').is_some_and(|i| name[i + 1..name.len() - 1].chars().all(|c| c.is_ascii_digit())))
}

/// Finds duplicate files under `root` that are at least `min_size` bytes.
/// Groups are sorted by wasted space, largest first; files in a group are
/// sorted oldest first.
pub fn find(root: &Path, min_size: u64, progress: &Progress) -> Option<Vec<Group>> {
    let files = collect(root, min_size, progress);
    if progress.cancel.load(Ordering::Relaxed) {
        return None;
    }
    progress.phase.store(1, Ordering::Relaxed);

    let mut by_size: HashMap<u64, Vec<FileInfo>> = HashMap::new();
    for f in files {
        by_size.entry(f.size).or_default().push(f);
    }
    let candidates: Vec<Vec<FileInfo>> = by_size.into_values().filter(|g| g.len() > 1).collect();
    let count: u64 = candidates.iter().map(|g| g.len() as u64).sum();
    progress.total.store(count * 2, Ordering::Relaxed);

    let groups = refine(candidates, |f| quick_hash(&f.path, f.size), progress);
    // Files left out by the quick pass count as done for the full pass too.
    let remaining: u64 = groups.iter().map(|g| g.len() as u64).sum();
    progress.done.fetch_add(count - remaining, Ordering::Relaxed);
    let groups = refine(groups, |f| full_hash(&f.path, &progress.cancel), progress);
    if progress.cancel.load(Ordering::Relaxed) {
        return None;
    }

    let mut out: Vec<Group> = groups
        .into_iter()
        .map(|mut files| {
            // Oldest first; with equal dates, names that look like copies go last.
            files.sort_by(|a, b| {
                a.modified.cmp(&b.modified).then(looks_like_copy(&a.path).cmp(&looks_like_copy(&b.path))).then(a.path.cmp(&b.path))
            });
            Group { size: files[0].size, files }
        })
        .collect();
    out.sort_by(|a, b| b.wasted().cmp(&a.wasted()).then(a.files[0].path.cmp(&b.files[0].path)));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_duplicates() {
        let dir = std::env::temp_dir().join(format!("gzclean-dupes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("x/y")).unwrap();
        std::fs::create_dir_all(dir.join("AppData")).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut big2 = big.clone();
        big2[150_000] ^= 1; // same size, same head and tail, different middle
        std::fs::write(dir.join("a.bin"), &big).unwrap();
        std::fs::write(dir.join("x/b.bin"), &big).unwrap();
        std::fs::write(dir.join("x/y/c.bin"), &big2).unwrap();
        std::fs::write(dir.join("AppData/d.bin"), &big).unwrap();
        std::fs::write(dir.join("s1"), b"tiny").unwrap();
        std::fs::write(dir.join("s2"), b"tiny").unwrap();
        let p = Progress::default();
        let groups = find(&dir, 10, &p).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].wasted(), 300_000);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
