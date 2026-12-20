//! Quick clean-up suggestions: Recycle Bin, temporary files, browser caches,
//! Windows Update downloads, error reports and old downloads.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::i18n::tx;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Id {
    RecycleBin,
    UserTemp,
    WindowsTemp,
    BrowserCache,
    UpdateCache,
    ErrorReports,
    Thumbnails,
    OldDownloads,
}

pub const ALL: [Id; 8] = [
    Id::RecycleBin,
    Id::UserTemp,
    Id::WindowsTemp,
    Id::BrowserCache,
    Id::UpdateCache,
    Id::ErrorReports,
    Id::Thumbnails,
    Id::OldDownloads,
];

/// Days after which a download counts as "old".
const OLD_DOWNLOAD_DAYS: u64 = 90;

impl Id {
    pub fn name(self) -> &'static str {
        match self {
            Id::RecycleBin => tx("Recycle Bin", "Papelera de reciclaje"),
            Id::UserTemp => tx("Temporary files", "Archivos temporales"),
            Id::WindowsTemp => tx("Windows temporary files", "Temporales de Windows"),
            Id::BrowserCache => tx("Browser cache", "Caché de los navegadores"),
            Id::UpdateCache => tx("Windows Update downloads", "Descargas de Windows Update"),
            Id::ErrorReports => tx("Error reports and crash dumps", "Informes de errores"),
            Id::Thumbnails => tx("Thumbnail cache", "Caché de miniaturas"),
            Id::OldDownloads => tx("Old downloads", "Descargas antiguas"),
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Id::RecycleBin => tx(
                "Files you already deleted. Emptying it frees the space for good.",
                "Archivos que ya borraste. Vaciarla libera el espacio definitivamente.",
            ),
            Id::UserTemp => tx(
                "Leftovers that programs create while they work and forget to delete.",
                "Restos que crean los programas mientras funcionan y se olvidan de borrar.",
            ),
            Id::WindowsTemp => tx(
                "Temporary files created by Windows and installers.",
                "Archivos temporales que crean Windows y los instaladores.",
            ),
            Id::BrowserCache => tx(
                "Copies of web pages kept by Chrome, Edge, Firefox, Brave and Opera. Your passwords and history are kept. Close the browser first.",
                "Copias de páginas web que guardan Chrome, Edge, Firefox, Brave y Opera. Tus contraseñas e historial se mantienen. Cierra el navegador antes.",
            ),
            Id::UpdateCache => tx(
                "Update files Windows already installed.",
                "Archivos de actualizaciones que Windows ya instaló.",
            ),
            Id::ErrorReports => tx(
                "Reports saved when a program or Windows crashed.",
                "Informes que se guardan cuando un programa o Windows falla.",
            ),
            Id::Thumbnails => tx(
                "Image previews for folders. Windows rebuilds them when needed.",
                "Vistas previas de imágenes de las carpetas. Windows las vuelve a crear cuando hacen falta.",
            ),
            Id::OldDownloads => tx(
                "Files in Downloads you haven't touched in 3 months. They go to the Recycle Bin.",
                "Archivos de Descargas que no tocas desde hace 3 meses. Se mueven a la Papelera.",
            ),
        }
    }

    /// Whether the item is selected by default.
    pub fn default_checked(self) -> bool {
        !matches!(self, Id::OldDownloads | Id::RecycleBin)
    }

    pub fn icon(self) -> i32 {
        match self {
            Id::RecycleBin => 0,
            Id::UserTemp | Id::WindowsTemp => 1,
            Id::BrowserCache => 2,
            Id::UpdateCache => 3,
            Id::ErrorReports => 4,
            Id::Thumbnails => 5,
            Id::OldDownloads => 6,
        }
    }
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from)
}

/// Folders whose whole content can be deleted for an item.
fn folders(id: Id) -> Vec<PathBuf> {
    let local = env_path("LOCALAPPDATA");
    let roaming = env_path("APPDATA");
    let windir = env_path("SystemRoot").or_else(|| env_path("windir"));
    let program_data = env_path("ProgramData");
    let mut v = Vec::new();
    match id {
        Id::UserTemp => v.extend(env_path("TEMP")),
        Id::WindowsTemp => v.extend(windir.map(|w| w.join("Temp"))),
        Id::UpdateCache => v.extend(windir.map(|w| w.join(r"SoftwareDistribution\Download"))),
        Id::ErrorReports => {
            if let Some(pd) = program_data {
                v.push(pd.join(r"Microsoft\Windows\WER\ReportArchive"));
                v.push(pd.join(r"Microsoft\Windows\WER\ReportQueue"));
            }
            if let Some(l) = &local {
                v.push(l.join("CrashDumps"));
                v.push(l.join(r"Microsoft\Windows\WER\ReportArchive"));
                v.push(l.join(r"Microsoft\Windows\WER\ReportQueue"));
            }
        }
        Id::BrowserCache => {
            if let Some(l) = &local {
                for browser in [
                    r"Google\Chrome\User Data",
                    r"Microsoft\Edge\User Data",
                    r"BraveSoftware\Brave-Browser\User Data",
                    r"Vivaldi\User Data",
                ] {
                    chromium_caches(&l.join(browser), &mut v);
                }
                // Opera keeps its cache under Local, profile under Roaming.
                for opera in [r"Opera Software\Opera Stable", r"Opera Software\Opera GX Stable"] {
                    for sub in ["Cache", "Code Cache", "GPUCache"] {
                        v.push(l.join(opera).join(sub));
                    }
                }
                if let Ok(rd) = std::fs::read_dir(l.join(r"Mozilla\Firefox\Profiles")) {
                    for p in rd.flatten() {
                        v.push(p.path().join("cache2"));
                        v.push(p.path().join("startupCache"));
                    }
                }
            }
            let _ = roaming;
        }
        Id::RecycleBin | Id::Thumbnails | Id::OldDownloads => {}
    }
    v.retain(|p| p.is_dir());
    v
}

/// Cache folders of every profile of a Chromium-based browser.
fn chromium_caches(user_data: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(user_data) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == "Default" || name.starts_with("Profile ") || name == "Guest Profile" {
            for sub in ["Cache", "Code Cache", "GPUCache", r"Service Worker\CacheStorage"] {
                out.push(e.path().join(sub));
            }
        }
    }
    for shared in ["ShaderCache", "GrShaderCache", "component_crx_cache"] {
        out.push(user_data.join(shared));
    }
}

/// Individual files for items that are not whole folders.
fn files(id: Id) -> Vec<(PathBuf, u64)> {
    match id {
        Id::Thumbnails => {
            let Some(dir) = env_path("LOCALAPPDATA").map(|l| l.join(r"Microsoft\Windows\Explorer")) else {
                return Vec::new();
            };
            let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
            rd.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    (n.starts_with("thumbcache_") || n.starts_with("iconcache_")) && n.ends_with(".db")
                })
                .filter_map(|e| Some((e.path(), e.metadata().ok()?.len())))
                .collect()
        }
        Id::OldDownloads => {
            let Some(dir) = dirs::download_dir() else { return Vec::new() };
            let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
            let cutoff = SystemTime::now() - Duration::from_secs(OLD_DOWNLOAD_DAYS * 86_400);
            rd.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    if name == "desktop.ini" {
                        return None;
                    }
                    // Newest of modified/created: a file downloaded recently can carry an old date.
                    let newest = [m.modified().ok(), m.created().ok()].into_iter().flatten().max()?;
                    if newest > cutoff {
                        return None;
                    }
                    let size = if m.is_dir() { crate::programs::folder_size(&e.path()) } else { m.len() };
                    Some((e.path(), size))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn dir_size(p: &Path) -> u64 {
    crate::programs::folder_size(p)
}

/// Measures how much an item would free.
pub fn measure(id: Id) -> u64 {
    match id {
        Id::RecycleBin => crate::sys::recycle_bin_size().0,
        Id::Thumbnails | Id::OldDownloads => files(id).iter().map(|(_, s)| s).sum(),
        _ => folders(id).iter().map(|f| dir_size(f)).sum(),
    }
}

/// Deletes everything inside `dir` that can be deleted, keeping `dir` itself.
/// Files in use are skipped. Returns the bytes freed.
fn empty_dir(dir: &Path) -> u64 {
    let mut freed = 0;
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let path = e.path();
        if ft.is_symlink() {
            // Remove the link itself, never what it points to.
            let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path));
        } else if ft.is_dir() {
            freed += empty_dir(&path);
            let _ = std::fs::remove_dir(&path);
        } else {
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&path).is_ok() {
                freed += size;
            }
        }
    }
    freed
}

/// Cleans an item. Returns the bytes freed.
pub fn clean(id: Id) -> u64 {
    match id {
        Id::RecycleBin => {
            let before = crate::sys::recycle_bin_size().0;
            if crate::sys::empty_recycle_bin().is_ok() {
                before.saturating_sub(crate::sys::recycle_bin_size().0)
            } else {
                0
            }
        }
        Id::OldDownloads => {
            let items = files(id);
            let total: u64 = items.iter().map(|(_, s)| s).sum();
            let paths: Vec<PathBuf> = items.into_iter().map(|(p, _)| p).collect();
            if crate::sys::recycle(&paths).is_ok() {
                total
            } else {
                0
            }
        }
        Id::Thumbnails => files(id)
            .into_iter()
            .filter(|(p, _)| std::fs::remove_file(p).is_ok())
            .map(|(_, s)| s)
            .sum(),
        _ => folders(id).iter().map(|f| empty_dir(f)).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_dir_keeps_root() {
        let dir = std::env::temp_dir().join(format!("gzclean-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
        std::fs::write(dir.join("a.tmp"), [0u8; 100]).unwrap();
        std::fs::write(dir.join("sub/deeper/b.tmp"), [0u8; 50]).unwrap();
        assert_eq!(empty_dir(&dir), 150);
        assert!(dir.is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }
}
