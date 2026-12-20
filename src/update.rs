//! Updates itself from the GitHub releases of gz-tools/gz-clean.
//!
//! The installed copy (MSI, in Program Files) downloads the new `.msi` and runs
//! it once the app has closed; the portable copy swaps its own `.exe` (Windows
//! lets a running program be renamed) and starts the new one. Every download
//! must match the SHA-256 published with the release in `SHA256SUMS.txt`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::i18n::tx;

pub const REPO: &str = "gz-tools/gz-clean";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A newer release, with the file this copy needs to update itself.
#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// Installed with the MSI (lives in Program Files).
    Installed,
    /// The single portable `.exe`, wherever it is.
    Portable,
}

/// `true` when `latest` (a tag like `v1.2.3`) is a newer version than `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        let v = v.trim().trim_start_matches(['v', 'V']);
        // Pre-releases ("1.2.0-beta") are never offered.
        if v.contains('-') {
            return None;
        }
        v.split('.').map(|p| p.parse().ok()).collect()
    }
    match (parts(current), parts(latest)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            b > a
        }
        _ => false,
    }
}

/// How this copy was installed, from where the running `.exe` is.
pub fn flavor() -> Flavor {
    let Ok(exe) = std::env::current_exe() else { return Flavor::Portable };
    let installed = ["ProgramW6432", "ProgramFiles"].iter().filter_map(std::env::var_os).any(|pf| {
        let dir = PathBuf::from(pf).join("gz-clean");
        exe.parent().is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&dir.to_string_lossy()))
    });
    if installed {
        Flavor::Installed
    } else {
        Flavor::Portable
    }
}

/// The file of a release this copy updates from.
pub fn asset_for(flavor: Flavor, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match flavor {
        Flavor::Installed => name.starts_with("gz-clean-") && name.ends_with("-x64.msi"),
        Flavor::Portable => name.starts_with("gz-clean-") && name.ends_with("-portable.exe"),
    }
}

/// The SHA-256 of `name` in a `SHA256SUMS.txt` (`<hex>  <name>` per line).
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file.eq_ignore_ascii_case(name) && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        // Windows' own TLS and certificates (SChannel): nothing extra in the .exe.
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .user_agent(format!("gz-clean/{VERSION}"))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn api_url() -> String {
    // Lets the updater be tried against a test server in development builds.
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("GZ_CLEAN_UPDATE_API") {
        return url;
    }
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

/// Asks GitHub for the latest release. `Ok(None)` when this is the latest.
pub fn check() -> Result<Option<Release>, String> {
    let json: serde_json::Value = match agent().get(api_url()).header("Accept", "application/vnd.github+json").call() {
        Ok(r) => r,
        // No release published yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    }
    .body_mut()
        .read_json()
        .map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().ok_or(tx("the release has no version", "la versión publicada no tiene número"))?;
    if !is_newer(VERSION, tag) || json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) {
        return Ok(None);
    }
    let assets = json["assets"].as_array().ok_or(tx("the release has no files", "la versión publicada no tiene archivos"))?;
    let url_of = |pick: &dyn Fn(&str) -> bool| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            let url = a["browser_download_url"].as_str()?;
            pick(name).then(|| (name.to_string(), url.to_string()))
        })
    };
    let flavor = flavor();
    let (asset_name, asset_url) = url_of(&|n| asset_for(flavor, n)).ok_or(tx("the release has no file for this copy", "la versión publicada no tiene archivo para esta copia"))?;
    let (_, sums_url) = url_of(&|n| n.eq_ignore_ascii_case("SHA256SUMS.txt")).ok_or(tx("the release has no SHA256SUMS.txt", "la versión publicada no tiene SHA256SUMS.txt"))?;
    Ok(Some(Release { version: tag.trim_start_matches(['v', 'V']).to_string(), asset_name, asset_url, sums_url }))
}

/// Downloads the release's file into `dir`, checking its SHA-256. Calls
/// `progress` with 0..1 while it goes.
pub fn download(rel: &Release, dir: &Path, progress: &dyn Fn(f32)) -> Result<PathBuf, String> {
    let agent = agent();
    let sums = agent
        .get(&rel.sums_url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let want = sum_for(&sums, &rel.asset_name).ok_or(tx("the file is not in SHA256SUMS.txt", "el archivo no está en SHA256SUMS.txt"))?;

    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(&rel.asset_name);
    let part = dir.join(format!("{}.part", rel.asset_name));
    let mut resp = agent.get(&rel.asset_url).call().map_err(|e| e.to_string())?;
    let total = resp.body().content_length().unwrap_or(0);
    let mut reader = resp.body_mut().with_config().limit(512 * 1024 * 1024).reader();
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        if total > 0 {
            progress(got as f32 / total as f32);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    let have: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if have != want {
        let _ = std::fs::remove_file(&part);
        return Err(tx("the download does not match its SHA-256", "la descarga no coincide con su SHA-256").into());
    }
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Where updates are downloaded.
pub fn download_dir() -> PathBuf {
    crate::settings::data_dir().join("updates")
}

/// Removes what an earlier update left behind (the old portable `.exe` and the
/// downloaded files).
pub fn tidy() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
    let _ = std::fs::remove_dir_all(download_dir());
}

/// Puts the downloaded file in place and starts the new version. The caller
/// must quit the app right after `Ok`.
#[cfg(windows)]
pub fn apply(file: &Path, flavor: Flavor) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match flavor {
        Flavor::Portable => {
            let old = exe.with_extension("exe.old");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
            if let Err(e) = std::fs::copy(file, &exe) {
                let _ = std::fs::rename(&old, &exe);
                return Err(e.to_string());
            }
            std::process::Command::new(&exe)
                .creation_flags(DETACHED_PROCESS)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        Flavor::Installed => {
            // Waits for this process to close, installs over it and opens the
            // new version. The app already runs as administrator, so does this.
            // A hidden console (not a detached process), so that the commands
            // it runs do not open windows of their own.
            let pid = std::process::id();
            let script = file.with_extension("cmd");
            let body = format!(
                "@echo off\r\n\
                 :wait\r\n\
                 tasklist /fi \"PID eq {pid}\" | find \"{pid}\" >nul && (ping -n 2 127.0.0.1 >nul & goto wait)\r\n\
                 msiexec /i \"{msi}\" /passive /norestart\r\n\
                 start \"\" \"{exe}\"\r\n",
                msi = file.display(),
                exe = exe.display(),
            );
            std::fs::write(&script, body).map_err(|e| e.to_string())?;
            std::process::Command::new("cmd.exe")
                .arg("/c")
                .arg(&script)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply(_file: &Path, _flavor: Flavor) -> Result<(), String> {
    Err(tx("updates install only on Windows", "las actualizaciones solo se instalan en Windows").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.9.9", "v1.0"));
        assert!(!is_newer("0.2.0", "v0.2.0"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
        assert!(!is_newer("0.1.0", "v0.2.0-beta"));
        assert!(!is_newer("0.1.0", "nightly"));
    }

    #[test]
    fn assets() {
        assert!(asset_for(Flavor::Installed, "gz-clean-0.2.0-x64.msi"));
        assert!(!asset_for(Flavor::Installed, "gz-clean-0.2.0-portable.exe"));
        assert!(asset_for(Flavor::Portable, "gz-clean-0.2.0-portable.exe"));
        assert!(!asset_for(Flavor::Portable, "SHA256SUMS.txt"));
    }

    #[test]
    fn sums() {
        let h = "a".repeat(64);
        let sums = format!("{h}  gz-clean-0.2.0-x64.msi\r\n{}  gz-clean-0.2.0-portable.exe\r\n", "b".repeat(64));
        assert_eq!(sum_for(&sums, "gz-clean-0.2.0-x64.msi"), Some(h));
        assert_eq!(sum_for(&sums, "gz-clean-0.2.0-portable.exe"), Some("b".repeat(64)));
        assert_eq!(sum_for(&sums, "other.exe"), None);
        assert_eq!(sum_for("xyz  gz-clean-0.2.0-x64.msi", "gz-clean-0.2.0-x64.msi"), None);
    }
}
