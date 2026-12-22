//! Desktop programs from the registry `Uninstall` keys (what "Apps & features"
//! shows), in the machine-wide 64-bit and 32-bit views and the per-user hive.

use std::path::{Path, PathBuf};

use winreg::enums::*;
use winreg::RegKey;

use super::{command, Kind, Program, RegLocation};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

fn hive(machine: bool) -> RegKey {
    RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}

fn view_flag(wow64: bool) -> u32 {
    if wow64 {
        KEY_WOW64_32KEY
    } else {
        KEY_WOW64_64KEY
    }
}

pub fn list() -> Vec<Program> {
    let mut out: Vec<Program> = Vec::new();
    // (machine, wow64). HKCU is shared between views, so it is read once.
    for (machine, wow64) in [(true, false), (true, true), (false, false)] {
        let Ok(root) = hive(machine).open_subkey_with_flags(UNINSTALL, KEY_READ | view_flag(wow64)) else {
            continue;
        };
        for name in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey_with_flags(&name, KEY_READ | view_flag(wow64)) else { continue };
            if let Some(p) = read_program(&key, RegLocation { machine, wow64, key_name: name }) {
                // The same product can be registered in both views.
                if !out.iter().any(|o| o.name == p.name && o.version == p.version && o.publisher == p.publisher) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn get_str(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn get_dword(key: &RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}

fn read_program(key: &RegKey, reg: RegLocation) -> Option<Program> {
    let name = get_str(key, "DisplayName")?;
    // Hidden components, updates and patches are not shown by Windows either.
    if get_dword(key, "SystemComponent") == Some(1) || get_str(key, "ParentKeyName").is_some() {
        return None;
    }
    if let Some(rt) = get_str(key, "ReleaseType") {
        let rt = rt.to_ascii_lowercase();
        if rt.contains("update") || rt.contains("hotfix") {
            return None;
        }
    }
    let uninstall_string = get_str(key, "UninstallString");
    let quiet_uninstall_string = get_str(key, "QuietUninstallString");
    let is_msi = get_dword(key, "WindowsInstaller") == Some(1);
    let msi_product_code = if is_msi && reg.key_name.starts_with('{') && reg.key_name.len() == 38 {
        Some(reg.key_name.clone())
    } else {
        None
    };
    if uninstall_string.is_none() && quiet_uninstall_string.is_none() && msi_product_code.is_none() {
        return None; // nothing we could run
    }
    // Some entries give the uninstall command as the one to modify it.
    let modify_command = if get_dword(key, "NoModify") == Some(1) && get_dword(key, "NoRepair") == Some(1) {
        None
    } else if let Some(code) = &msi_product_code {
        Some(format!("msiexec.exe /I{code}"))
    } else {
        get_str(key, "ModifyPath").filter(|m| Some(m) != uninstall_string.as_ref() && !m.to_ascii_lowercase().contains("/x"))
    };
    let size = get_dword(key, "EstimatedSize").map(|kb| kb as u64 * 1024).unwrap_or(0);
    let install_date = get_str(key, "InstallDate")
        .filter(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()))
        .map(|d| format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))
        .unwrap_or_default();
    let install_location = get_str(key, "InstallLocation")
        .map(|l| PathBuf::from(crate::sys::expand_env(l.trim_matches('"'))))
        .filter(|p| p.is_absolute());
    let icon = get_str(key, "DisplayIcon").and_then(|v| crate::sys::parse_icon_location(&v)).or_else(|| {
        uninstall_string
            .as_deref()
            .and_then(|u| command::split(u, &|p: &Path| p.is_file()))
            .filter(|c| !c.exe.to_string_lossy().to_ascii_lowercase().contains("msiexec"))
            .map(|c| (c.exe, 0))
    });
    Some(Program {
        name,
        publisher: get_str(key, "Publisher").unwrap_or_default(),
        version: get_str(key, "DisplayVersion").unwrap_or_default(),
        size,
        install_date,
        kind: Kind::Desktop,
        uninstall_string,
        quiet_uninstall_string,
        modify_command,
        install_location,
        icon,
        msi_product_code,
        reg: Some(reg),
        package_full_name: None,
        logo: None,
    })
}

pub fn exists(reg: &RegLocation) -> bool {
    hive(reg.machine)
        .open_subkey_with_flags(format!(r"{UNINSTALL}\{}", reg.key_name), KEY_READ | view_flag(reg.wow64))
        .is_ok()
}
