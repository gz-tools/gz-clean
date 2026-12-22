//! Installed programs: listing, uninstalling and cleaning up leftovers.

pub mod command;
pub mod leftovers;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod store;
pub mod uninstall;

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Classic desktop program registered under `...\CurrentVersion\Uninstall`.
    Desktop,
    /// Microsoft Store / MSIX package.
    Store,
}

/// Where a desktop program's uninstall entry lives in the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegLocation {
    /// `true` for HKEY_LOCAL_MACHINE, `false` for HKEY_CURRENT_USER.
    pub machine: bool,
    /// `true` when the entry is in the 32-bit view (WOW6432Node).
    pub wow64: bool,
    pub key_name: String,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// Bytes; 0 when unknown.
    pub size: u64,
    /// `YYYY-MM-DD` or empty.
    pub install_date: String,
    pub kind: Kind,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    /// Opens the installer to change or repair the program.
    pub modify_command: Option<String>,
    pub install_location: Option<PathBuf>,
    pub icon: Option<(PathBuf, i32)>,
    /// Windows Installer product code (`{GUID}`) for MSI-based programs.
    pub msi_product_code: Option<String>,
    pub reg: Option<RegLocation>,
    /// Package full name for Store apps.
    pub package_full_name: Option<String>,
    /// Logo image file for Store apps.
    pub logo: Option<PathBuf>,
}

impl Program {
    /// Stable identifier, unique among installed programs.
    pub fn key(&self) -> String {
        match (&self.reg, &self.package_full_name) {
            (Some(r), _) => format!("reg:{}:{}:{}", r.machine as u8, r.wow64 as u8, r.key_name),
            (None, Some(p)) => format!("store:{p}"),
            _ => format!("name:{}", self.name),
        }
    }
}

/// Lists installed programs (desktop + Store), sorted by name.
pub fn list() -> Vec<Program> {
    #[allow(unused_mut)]
    let mut out: Vec<Program> = Vec::new();
    #[cfg(windows)]
    {
        out.extend(registry::list());
        out.extend(store::list());
    }
    #[cfg(not(windows))]
    {
        if std::env::var_os("GZ_CLEAN_DEMO").is_some() {
            out.extend(demo());
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Whether the program's uninstall entry is still present.
pub fn still_installed(p: &Program) -> bool {
    #[cfg(windows)]
    {
        match (&p.reg, &p.package_full_name) {
            (Some(r), _) => registry::exists(r),
            (None, Some(full)) => store::exists(full),
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        false
    }
}

/// Fills in missing sizes from the install folder (slow, run in background).
pub fn folder_size(path: &std::path::Path) -> u64 {
    fn walk(p: &std::path::Path, depth: usize, budget: &mut u32) -> u64 {
        if depth > 12 || *budget == 0 {
            return 0;
        }
        let Ok(rd) = std::fs::read_dir(p) else { return 0 };
        let mut total = 0;
        for e in rd.flatten() {
            *budget = budget.saturating_sub(1);
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                total += walk(&e.path(), depth + 1, budget);
            } else if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
        total
    }
    let mut budget = 200_000;
    walk(path, 0, &mut budget)
}

/// Sample data to develop the UI on non-Windows systems.
#[cfg(not(windows))]
fn demo() -> Vec<Program> {
    let mk = |name: &str, publisher: &str, version: &str, mb: u64, date: &str, store: bool| Program {
        name: name.into(),
        publisher: publisher.into(),
        version: version.into(),
        size: mb * 1024 * 1024,
        install_date: date.into(),
        kind: if store { Kind::Store } else { Kind::Desktop },
        uninstall_string: (!store).then(|| format!("\"C:\\Program Files\\{name}\\uninstall.exe\"")),
        quiet_uninstall_string: None,
        modify_command: None,
        install_location: None,
        icon: None,
        msi_product_code: None,
        reg: (!store).then(|| RegLocation { machine: true, wow64: false, key_name: name.into() }),
        package_full_name: store.then(|| format!("{name}_1.0.0.0_x64__abc")),
        logo: None,
    };
    vec![
        mk("Google Chrome", "Google LLC", "131.0.6778.86", 412, "2024-11-20", false),
        mk("Mozilla Firefox (x64 es-ES)", "Mozilla", "133.0", 245, "2024-12-01", false),
        mk("7-Zip 24.08 (x64)", "Igor Pavlov", "24.08", 6, "2024-08-11", false),
        mk("Steam", "Valve Corporation", "2.10.91.91", 1240, "2023-05-02", false),
        mk("Spotify", "Spotify AB", "1.2.50", 389, "2024-10-14", true),
        mk("VLC media player", "VideoLAN", "3.0.21", 168, "2024-06-10", false),
        mk("Microsoft Teams", "Microsoft Corporation", "24295.605", 520, "2024-11-02", true),
        mk("Adobe Acrobat Reader (64-bit)", "Adobe", "24.004.20272", 1100, "2024-09-30", false),
        mk("Discord", "Discord Inc.", "1.0.9172", 450, "2024-12-03", false),
        mk("WinRAR 7.01 (64-bit)", "win.rar GmbH", "7.01", 9, "2024-07-21", false),
        mk("Zoom Workplace", "Zoom Video Communications", "6.2.11", 310, "2024-10-25", false),
        mk("Notepad++ (64-bit x64)", "Notepad++ Team", "8.7.1", 15, "2024-10-30", false),
    ]
}
