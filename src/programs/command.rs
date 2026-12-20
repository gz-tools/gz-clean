//! Parsing of uninstall command lines and detection of the installer
//! technology, to know how to run an uninstaller silently.

use std::path::{Path, PathBuf};

/// A command line split into the executable and its raw arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub exe: PathBuf,
    pub args: String,
}

/// Splits a registry command line. Handles quoted paths, unquoted paths with
/// spaces (`C:\Program Files\X\uninst.exe /S`) and bare executables.
pub fn split(cmd: &str, exists: &dyn Fn(&Path) -> bool) -> Option<CommandLine> {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return None;
    }
    if let Some(rest) = cmd.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(CommandLine { exe: PathBuf::from(&rest[..end]), args: rest[end + 1..].trim().to_string() });
    }
    // Unquoted: try every prefix ending at a space until an existing file is found.
    let mut candidates = Vec::new();
    for (i, c) in cmd.char_indices() {
        if c == ' ' {
            candidates.push(i);
        }
    }
    candidates.push(cmd.len());
    for &end in &candidates {
        let exe = &cmd[..end];
        if exists(Path::new(exe)) {
            return Some(CommandLine { exe: PathBuf::from(exe), args: cmd[end..].trim().to_string() });
        }
    }
    // Fall back to the first prefix that ends in ".exe".
    for &end in &candidates {
        if cmd[..end].to_ascii_lowercase().ends_with(".exe") {
            return Some(CommandLine { exe: PathBuf::from(&cmd[..end]), args: cmd[end..].trim().to_string() });
        }
    }
    let end = candidates[0];
    Some(CommandLine { exe: PathBuf::from(&cmd[..end]), args: cmd[end..].trim().to_string() })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installer {
    Msi,
    Inno,
    Nsis,
    Unknown,
}

/// Recognises the installer technology from the uninstaller executable.
pub fn detect(exe: &Path, read_head: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Installer {
    // Split on both separators: registry paths always use backslashes.
    let full = exe.to_string_lossy().to_ascii_lowercase();
    let file = full.rsplit(['\\', '/']).next().unwrap_or_default().to_string();
    if file == "msiexec.exe" || file == "msiexec" {
        return Installer::Msi;
    }
    // Inno Setup always names its uninstaller unins000.exe, unins001.exe...
    if file.len() == 12 && file.starts_with("unins") && file.ends_with(".exe") && file[5..8].bytes().all(|b| b.is_ascii_digit()) {
        return Installer::Inno;
    }
    if let Some(head) = read_head(exe) {
        if contains(&head, b"Nullsoft") || contains(&head, b"NSIS") {
            return Installer::Nsis;
        }
        if contains(&head, b"Inno Setup") {
            return Installer::Inno;
        }
    }
    Installer::Unknown
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Extracts a `{GUID}` product code from an msiexec command line.
pub fn msi_product_code(args: &str) -> Option<String> {
    let start = args.find('{')?;
    let end = args[start..].find('}')? + start;
    let code = &args[start..=end];
    (code.len() == 38).then(|| code.to_string())
}

/// How to launch an uninstaller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub exe: PathBuf,
    pub args: String,
    /// True when the uninstaller should run without showing any window.
    pub silent: bool,
}

/// Builds the command used to uninstall a program.
///
/// * MSI: `msiexec /X{code}` (+ `/qn /norestart` when quiet).
/// * Inno Setup: `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`.
/// * NSIS: `/S`, plus `_?=<dir>` so the uninstaller runs in place and we can
///   wait for it (otherwise it copies itself to %TEMP% and exits at once).
/// * Anything else: `QuietUninstallString` if the program provides one,
///   otherwise the normal, interactive uninstaller.
pub fn plan(
    uninstall: Option<&str>,
    quiet_uninstall: Option<&str>,
    msi_code: Option<&str>,
    quiet: bool,
    exists: &dyn Fn(&Path) -> bool,
    read_head: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> Option<Plan> {
    let msiexec = || PathBuf::from("msiexec.exe");
    if let Some(code) = msi_code {
        let args = if quiet { format!("/X{code} /qn /norestart") } else { format!("/X{code}") };
        return Some(Plan { exe: msiexec(), args, silent: quiet });
    }
    if let Some(cmd) = uninstall.and_then(|u| split(u, exists)) {
        match detect(&cmd.exe, read_head) {
            Installer::Msi => {
                if let Some(code) = msi_product_code(&cmd.args) {
                    let args = if quiet { format!("/X{code} /qn /norestart") } else { format!("/X{code}") };
                    return Some(Plan { exe: msiexec(), args, silent: quiet });
                }
            }
            Installer::Inno if quiet => {
                return Some(Plan {
                    args: join(&cmd.args, "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"),
                    exe: cmd.exe,
                    silent: true,
                });
            }
            Installer::Nsis => {
                let exe = cmd.exe.to_string_lossy();
                let dir = exe.rsplit_once(['\\', '/']).map(|(d, _)| d.to_string()).unwrap_or_default();
                let mut args = cmd.args.clone();
                if quiet && !has_flag(&args, "/S") {
                    args = join(&args, "/S");
                }
                if !args.contains("_?=") && !dir.is_empty() {
                    // `_?=` must be the last argument and must not be quoted.
                    args = join(&args, &format!("_?={dir}"));
                }
                return Some(Plan { exe: cmd.exe, args, silent: quiet });
            }
            _ => {}
        }
        if quiet {
            if let Some(q) = quiet_uninstall.and_then(|q| split(q, exists)) {
                return Some(Plan { exe: q.exe, args: q.args, silent: true });
            }
        }
        return Some(Plan { exe: cmd.exe, args: cmd.args, silent: false });
    }
    if let Some(q) = quiet_uninstall.and_then(|q| split(q, exists)) {
        return Some(Plan { exe: q.exe, args: q.args, silent: true });
    }
    None
}

/// Whether a silent uninstall is possible without running anything.
pub fn can_be_quiet(
    uninstall: Option<&str>,
    quiet_uninstall: Option<&str>,
    msi_code: Option<&str>,
    exists: &dyn Fn(&Path) -> bool,
    read_head: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> bool {
    plan(uninstall, quiet_uninstall, msi_code, true, exists, read_head).is_some_and(|p| p.silent)
}

fn has_flag(args: &str, flag: &str) -> bool {
    args.split_whitespace().any(|a| a.eq_ignore_ascii_case(flag))
}

fn join(a: &str, b: &str) -> String {
    if a.trim().is_empty() {
        b.to_string()
    } else {
        format!("{} {}", a.trim(), b)
    }
}

/// Reads the first 512 KB of a file, enough to find installer signatures.
pub fn read_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.by_ref().take(512 * 1024).read_to_end(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_file(_: &Path) -> bool {
        false
    }
    fn no_head(_: &Path) -> Option<Vec<u8>> {
        None
    }

    #[test]
    fn splits_commands() {
        let c = split("\"C:\\Program Files\\App\\uninst.exe\" /x", &no_file).unwrap();
        assert_eq!(c.exe, PathBuf::from("C:\\Program Files\\App\\uninst.exe"));
        assert_eq!(c.args, "/x");
        let exists = |p: &Path| p == Path::new("C:\\Program Files\\App\\uninst.exe");
        let c = split("C:\\Program Files\\App\\uninst.exe /S", &exists).unwrap();
        assert_eq!(c.exe, PathBuf::from("C:\\Program Files\\App\\uninst.exe"));
        assert_eq!(c.args, "/S");
        let c = split("C:\\Program Files\\Other\\remove.exe --all", &no_file).unwrap();
        assert_eq!(c.exe, PathBuf::from("C:\\Program Files\\Other\\remove.exe"));
        assert_eq!(c.args, "--all");
        let c = split("MsiExec.exe /I{12345678-1234-1234-1234-123456789012}", &no_file).unwrap();
        assert_eq!(c.exe, PathBuf::from("MsiExec.exe"));
    }

    #[test]
    fn plans() {
        let code = "{12345678-1234-1234-1234-123456789012}";
        let p = plan(Some(&format!("MsiExec.exe /I{code}")), None, None, true, &no_file, &no_head).unwrap();
        assert_eq!(p.args, format!("/X{code} /qn /norestart"));
        assert!(p.silent);

        let p = plan(Some("\"C:\\X\\unins000.exe\""), None, None, true, &no_file, &no_head).unwrap();
        assert_eq!(p.args, "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART");

        let nsis = |_: &Path| Some(b"....Nullsoft Install System....".to_vec());
        let p = plan(Some("\"C:\\Program Files\\Y\\Uninstall Y.exe\""), None, None, true, &no_file, &nsis).unwrap();
        assert_eq!(p.args, "/S _?=C:\\Program Files\\Y");
        assert!(p.silent);

        let p = plan(Some("\"C:\\Z\\remove.exe\""), Some("\"C:\\Z\\remove.exe\" --quiet"), None, true, &no_file, &no_head)
            .unwrap();
        assert_eq!(p.args, "--quiet");
        let p = plan(Some("\"C:\\Z\\remove.exe\""), None, None, true, &no_file, &no_head).unwrap();
        assert!(!p.silent);
        assert!(!can_be_quiet(Some("\"C:\\Z\\remove.exe\""), None, None, &no_file, &no_head));
        assert!(can_be_quiet(None, None, Some(code), &no_file, &no_head));
    }
}
