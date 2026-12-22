//! Microsoft Store (MSIX/AppX) apps of the current user.

use std::path::PathBuf;

use windows::core::HSTRING;
use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;

use super::{Kind, Program};

pub fn list() -> Vec<Program> {
    let Ok(pm) = PackageManager::new() else { return Vec::new() };
    let Ok(packages) = pm.FindPackagesByUserSecurityId(&HSTRING::new()) else { return Vec::new() };
    let mut out = Vec::new();
    for pkg in packages {
        if let Some(p) = read(&pkg) {
            out.push(p);
        }
    }
    out
}

fn read(pkg: &Package) -> Option<Program> {
    if pkg.IsFramework().unwrap_or(true) || pkg.IsResourcePackage().unwrap_or(true) {
        return None;
    }
    // System apps (Settings, Edge, Store...) cannot be removed.
    if pkg.SignatureKind().ok()? == PackageSignatureKind::System {
        return None;
    }
    if pkg.IsStub().unwrap_or(false) {
        return None;
    }
    let id = pkg.Id().ok()?;
    let full_name = id.FullName().ok()?.to_string_lossy();
    let name = pkg.DisplayName().ok().map(|s| s.to_string_lossy()).filter(|s| !s.is_empty() && !s.starts_with("ms-resource:"))?;
    let v = id.Version().ok()?;
    let install_date = pkg
        .InstalledDate()
        .ok()
        .map(|d| {
            // 100 ns ticks since 1601-01-01.
            let unix = d.universal_time / 10_000_000 - 11_644_473_600;
            crate::fmt::date(unix)
        })
        .unwrap_or_default();
    let location = pkg.InstalledPath().ok().map(|p| PathBuf::from(p.to_string_lossy()));
    let logo = pkg.Logo().ok().and_then(|u| u.RawUri().ok()).and_then(|u| logo_path(&u.to_string_lossy()));
    Some(Program {
        name,
        publisher: pkg.PublisherDisplayName().map(|s| s.to_string_lossy()).unwrap_or_default(),
        version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
        size: 0,
        install_date,
        kind: Kind::Store,
        uninstall_string: None,
        quiet_uninstall_string: None,
        modify_command: None,
        install_location: location,
        icon: None,
        msi_product_code: None,
        reg: None,
        package_full_name: Some(full_name),
        logo,
    })
}

/// Turns a logo URI into an existing image file. Store apps ship several
/// scaled variants (`StoreLogo.scale-100.png`), and the URI names the base file.
fn logo_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///").unwrap_or(uri).replace("%20", " ").replace('/', "\\");
    let path = PathBuf::from(raw);
    if path.is_file() {
        return Some(path);
    }
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    let mut best: Option<PathBuf> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.starts_with(&format!("{stem}.")) && n.ends_with(".png") {
            // Prefer the 100% scale, then any.
            if n.contains("scale-100") || best.is_none() {
                best = Some(e.path());
            }
        }
    }
    best
}

pub fn exists(full_name: &str) -> bool {
    let Ok(pm) = PackageManager::new() else { return false };
    pm.FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &HSTRING::from(full_name)).is_ok_and(|p| p.Id().is_ok())
}

/// Removes a Store package; blocks until Windows reports the result.
pub fn remove(full_name: &str) -> Result<(), String> {
    let pm = PackageManager::new().map_err(|e| e.message())?;
    let result = pm.RemovePackageAsync(&HSTRING::from(full_name)).and_then(|op| op.join()).map_err(|e| e.message())?;
    let code = result.ExtendedErrorCode().map(|c| c.0).unwrap_or(0);
    if code != 0 {
        let text = result.ErrorText().map(|t| t.to_string_lossy()).unwrap_or_default();
        return Err(if text.is_empty() { format!("{code:#x}") } else { text });
    }
    Ok(())
}
