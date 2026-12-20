//! Programs that start with Windows. Enabling/disabling uses the same
//! `StartupApproved` registry values as Task Manager, so both stay in sync
//! and nothing is deleted.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `HKCU\...\Run`
    UserRun,
    /// `HKLM\...\Run`
    MachineRun,
    /// `HKLM\...\WOW6432Node\...\Run`
    MachineRun32,
    /// `%APPDATA%\...\Startup`
    UserFolder,
    /// `%ProgramData%\...\StartUp`
    CommonFolder,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub source: Source,
    pub enabled: bool,
    /// The program that runs, when it can be determined.
    pub exe: Option<PathBuf>,
    /// Value name (registry) or file name (startup folder).
    pub id: String,
}

/// Interprets a `StartupApproved` value: Task Manager writes `02 00 00 00 ...`
/// for enabled entries and `03 00 00 00 <FILETIME>` for disabled ones.
pub fn approved_enabled(bytes: Option<&[u8]>) -> bool {
    match bytes.and_then(|b| b.first()) {
        None => true,
        Some(&b) => b & 1 == 0,
    }
}

/// Value written to `StartupApproved` to enable or disable an entry.
pub fn approved_value(enabled: bool, now_filetime: u64) -> [u8; 12] {
    let mut v = [0u8; 12];
    if enabled {
        v[0] = 2;
    } else {
        v[0] = 3;
        v[4..12].copy_from_slice(&now_filetime.to_le_bytes());
    }
    v
}

pub fn list() -> Vec<Entry> {
    #[cfg(windows)]
    {
        win::list()
    }
    #[cfg(not(windows))]
    {
        demo()
    }
}

pub fn set_enabled(entry: &Entry, enabled: bool) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        win::set_enabled(entry, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (entry, enabled);
        Ok(())
    }
}

#[cfg(not(windows))]
fn demo() -> Vec<Entry> {
    if std::env::var_os("GZ_CLEAN_DEMO").is_none() {
        return Vec::new();
    }
    let mk = |name: &str, cmd: &str, source, enabled| Entry {
        name: name.into(),
        command: cmd.into(),
        source,
        enabled,
        exe: None,
        id: name.into(),
    };
    vec![
        mk("Discord", "\"C:\\Users\\Ana\\AppData\\Local\\Discord\\Update.exe\" --processStart Discord.exe", Source::UserRun, true),
        mk("Steam", "\"C:\\Program Files (x86)\\Steam\\steam.exe\" -silent", Source::UserRun, true),
        mk("Spotify", "C:\\Users\\Ana\\AppData\\Roaming\\Spotify\\Spotify.exe --autostart", Source::UserRun, false),
        mk("SecurityHealth", "%windir%\\system32\\SecurityHealthSystray.exe", Source::MachineRun, true),
        mk("OneDrive", "\"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe\" /background", Source::UserRun, true),
        mk("Zoom.lnk", "C:\\Users\\Ana\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe", Source::UserFolder, false),
    ]
}

#[cfg(windows)]
mod win {
    use super::*;
    use winreg::enums::*;
    use winreg::{RegKey, RegValue};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

    fn startup_folder(source: Source) -> Option<PathBuf> {
        match source {
            Source::UserFolder => std::env::var_os("APPDATA")
                .map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
            Source::CommonFolder => std::env::var_os("ProgramData")
                .map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
            _ => None,
        }
    }

    /// (hive, approved subkey) for a source.
    fn approved_location(source: Source) -> (RegKey, &'static str) {
        let (machine, sub) = match source {
            Source::UserRun => (false, "Run"),
            Source::MachineRun => (true, "Run"),
            Source::MachineRun32 => (true, "Run32"),
            Source::UserFolder => (false, "StartupFolder"),
            Source::CommonFolder => (true, "StartupFolder"),
        };
        (RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }), sub)
    }

    fn is_enabled(source: Source, id: &str) -> bool {
        let (hive, sub) = approved_location(source);
        let value = hive
            .open_subkey_with_flags(format!(r"{APPROVED}\{sub}"), KEY_READ | KEY_WOW64_64KEY)
            .and_then(|k| k.get_raw_value(id))
            .ok();
        approved_enabled(value.as_ref().map(|v| v.bytes.as_ref()))
    }

    fn exe_of(command: &str) -> Option<PathBuf> {
        let expanded = crate::sys::expand_env(command);
        crate::programs::command::split(&expanded, &|p: &std::path::Path| p.is_file())
            .map(|c| c.exe)
            .filter(|p| p.is_file())
    }

    pub fn list() -> Vec<Entry> {
        let mut out = Vec::new();
        for (source, machine, flag) in [
            (Source::UserRun, false, KEY_WOW64_64KEY),
            (Source::MachineRun, true, KEY_WOW64_64KEY),
            (Source::MachineRun32, true, KEY_WOW64_32KEY),
        ] {
            let hive = RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER });
            let Ok(key) = hive.open_subkey_with_flags(RUN, KEY_READ | flag) else { continue };
            for (name, _) in key.enum_values().flatten() {
                let Ok(command) = key.get_value::<String, _>(&name) else { continue };
                if command.trim().is_empty() {
                    continue;
                }
                out.push(Entry {
                    enabled: is_enabled(source, &name),
                    exe: exe_of(&command),
                    name: name.clone(),
                    command,
                    source,
                    id: name,
                });
            }
        }
        for source in [Source::UserFolder, Source::CommonFolder] {
            let Some(dir) = startup_folder(source) else { continue };
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if file.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let name = file.trim_end_matches(".lnk").trim_end_matches(".LNK").to_string();
                out.push(Entry {
                    enabled: is_enabled(source, &file),
                    command: e.path().display().to_string(),
                    exe: Some(e.path()),
                    name,
                    source,
                    id: file,
                });
            }
        }
        out.sort_by_key(|e| e.name.to_lowercase());
        out
    }

    pub fn set_enabled(entry: &Entry, enabled: bool) -> std::io::Result<()> {
        let (hive, sub) = approved_location(entry.source);
        let (key, _) = hive.create_subkey_with_flags(format!(r"{APPROVED}\{sub}"), KEY_ALL_ACCESS | KEY_WOW64_64KEY)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_secs() + 11_644_473_600) * 10_000_000)
            .unwrap_or(0);
        let bytes = approved_value(enabled, now);
        key.set_raw_value(&entry.id, &RegValue { bytes: bytes.to_vec().into(), vtype: REG_BINARY })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_values() {
        assert!(approved_enabled(None));
        assert!(approved_enabled(Some(&[2, 0, 0, 0])));
        assert!(approved_enabled(Some(&[6, 0, 0, 0])));
        assert!(!approved_enabled(Some(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
        let v = approved_value(false, 0x0102030405060708);
        assert_eq!(v[0], 3);
        assert_eq!(&v[4..], &0x0102030405060708u64.to_le_bytes());
        assert_eq!(approved_value(true, 99), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
}
