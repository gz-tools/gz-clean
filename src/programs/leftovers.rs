//! Finds what an uninstaller left behind: folders in Program Files and
//! AppData, Start menu and desktop shortcuts, and registry keys.
//!
//! Every finding gets a confidence level. Only "safe" findings are selected by
//! default. Files go to the Recycle Bin and registry keys are exported to a
//! `.reg` backup before they are deleted, so everything can be undone.

use std::path::{Path, PathBuf};

use super::{Kind, Program};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    High = 0,
    Medium = 1,
    Low = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Path(PathBuf),
    /// Registry key: hive (true = HKLM), 32-bit view, path below the hive.
    Registry { machine: bool, wow64: bool, key: String },
}

#[derive(Debug, Clone)]
pub struct Leftover {
    pub target: Target,
    pub confidence: Confidence,
    pub size: u64,
    pub program: String,
}

impl Leftover {
    pub fn display(&self) -> String {
        match &self.target {
            Target::Path(p) => p.display().to_string(),
            Target::Registry { machine, wow64, key } => {
                let hive = if *machine { "HKEY_LOCAL_MACHINE" } else { "HKEY_CURRENT_USER" };
                let view = if *wow64 { " (32-bit)" } else { "" };
                format!("{hive}\\{key}{view}")
            }
        }
    }

    pub fn is_registry(&self) -> bool {
        matches!(self.target, Target::Registry { .. })
    }

    pub fn is_dir(&self) -> bool {
        matches!(&self.target, Target::Path(p) if p.is_dir())
    }
}

/// Lowercase ASCII letters and digits only.
pub fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

const ARCH_WORDS: [&str; 10] = ["x64", "x86", "64-bit", "32-bit", "64bit", "32bit", "(64-bit)", "(32-bit)", "amd64", "win64"];
const COMPANY_SUFFIXES: [&str; 14] =
    ["inc", "llc", "ltd", "limited", "corporation", "corp", "gmbh", "ab", "co", "sa", "sl", "srl", "bv", "ag"];

/// Words after which a name says nothing about where its data is.
const GENERIC_WORDS: [&str; 8] = ["launcher", "client", "app", "desktop", "for", "para", "edition", "java"];

/// Folder and key names that are shared by many programs or by Windows itself.
const PROTECTED: [&str; 34] = [
    "microsoft", "windows", "commonfiles", "windowsapps", "packages", "temp", "tmp", "programs", "intel",
    "nvidia", "nvidiacorporation", "amd", "realtek", "classes", "policies", "wow6432node", "clients",
    "registeredapplications", "odbc", "microsoftnet", "dotnet", "internetexplorer", "windowsdefender",
    "windowsnt", "system", "system32", "users", "public", "default", "desktop", "startmenu", "startup",
    "crashdumps", "google",
];

#[derive(Debug, Default)]
pub struct Names {
    /// Normalized names that identify the program exactly.
    pub exact: Vec<String>,
    /// Shorter names that may also be of something else ("Minecraft Launcher"
    /// keeps its worlds in `.minecraft`, but "Epic Games Launcher" has the
    /// games themselves in `Epic Games`): never selected by default.
    pub related: Vec<String>,
    /// Normalized publisher.
    pub publisher: Option<String>,
}

/// Name variants used to recognise a program's folders and keys.
pub fn names_for(display_name: &str, publisher: &str, install_dir: Option<&Path>) -> Names {
    let mut exact = Vec::new();
    let mut push = |s: String| {
        if s.len() >= 3 && !exact.contains(&s) && !PROTECTED.contains(&s.as_str()) {
            exact.push(s);
        }
    };
    push(normalize(display_name));
    // "Mozilla Firefox (x64 es-ES) 133.0" -> "Mozilla Firefox"
    let mut base = display_name.to_string();
    if let Some(pos) = base.find('(') {
        base.truncate(pos);
    }
    let words: Vec<&str> = base
        .split_whitespace()
        .filter(|w| {
            let lw = w.to_ascii_lowercase();
            !ARCH_WORDS.contains(&lw.as_str())
                && !is_version(lw.strip_prefix('v').unwrap_or(&lw))
                && lw != "-"
        })
        .collect();
    push(normalize(&words.join(" ")));
    let publisher_norm = {
        let words: Vec<String> = publisher
            .split(|c: char| c.is_whitespace() || c == ',' || c == '.')
            .filter(|w| !w.is_empty())
            .map(|w| w.to_ascii_lowercase())
            .filter(|w| !COMPANY_SUFFIXES.contains(&w.as_str()))
            .collect();
        let p = normalize(&words.join(""));
        (p.len() >= 2).then_some(p)
    };
    // "Mozilla Firefox" by "Mozilla" -> "Firefox"
    if let Some(first) = words.first() {
        if publisher_norm.as_deref() == Some(normalize(first).as_str()) && words.len() > 1 {
            push(normalize(&words[1..].join(" ")));
        }
    }
    if let Some(dir) = install_dir {
        let dir = dir.to_string_lossy();
        let last = dir.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
        push(normalize(last));
    }
    let mut related = Vec::new();
    if let Some(cut) = words.iter().position(|w| GENERIC_WORDS.contains(&normalize(w).as_str())) {
        let short = normalize(&words[..cut].join(" "));
        if short.len() >= 4 && !exact.contains(&short) && !PROTECTED.contains(&short.as_str()) {
            related.push(short);
        }
    }
    Names { exact, related, publisher: publisher_norm }
}

/// "24.08", "3.0.21", "2024"...
fn is_version(w: &str) -> bool {
    w.chars().any(|c| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// How well a folder/key/shortcut name matches the program.
pub fn score(entry: &str, names: &Names) -> Option<Confidence> {
    let n = normalize(entry.trim_end_matches(".lnk").trim_end_matches(".LNK"));
    if n.len() < 3 || PROTECTED.contains(&n.as_str()) {
        return None;
    }
    if names.exact.contains(&n) {
        return Some(Confidence::High);
    }
    if names.related.contains(&n) {
        return Some(Confidence::Low);
    }
    let partial = names.exact.iter().any(|e| {
        (e.len() >= 5 && n.starts_with(e.as_str())) || (n.len() >= 5 && e.starts_with(&n) && n.len() * 10 >= e.len() * 6)
    });
    partial.then_some(Confidence::Low)
}

/// Directory listing as (name, is_dir).
pub type ListDir<'a> = &'a dyn Fn(&Path) -> Vec<(String, bool)>;

/// Looks for leftovers of `names` inside one base folder (and inside a
/// publisher folder found there).
pub fn scan_base(base: &Path, names: &Names, list: ListDir, out: &mut Vec<(PathBuf, Confidence)>) {
    for (entry, is_dir) in list(base) {
        let n = normalize(&entry);
        if let Some(c) = score(&entry, names) {
            out.push((base.join(&entry), c));
            // A doubtful match that is also the publisher's folder: look inside.
            if c == Confidence::High || names.publisher.as_deref() != Some(n.as_str()) {
                continue;
            }
        }
        if is_dir && names.publisher.as_deref() == Some(n.as_str()) {
            let pub_dir = base.join(&entry);
            let children = list(&pub_dir);
            let mut matched = 0;
            for (child, _) in &children {
                if let Some(c) = score(child, names) {
                    out.push((pub_dir.join(child), c));
                    matched += 1;
                }
            }
            // The publisher folder only contains this program: offer it too
            // (unless it is a shared vendor folder such as Microsoft or Google).
            if matched == children.len() && !PROTECTED.contains(&n.as_str()) {
                out.push((pub_dir, Confidence::Medium));
            }
        }
    }
}

/// Folders where programs leave data.
fn base_folders() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut v: Vec<PathBuf> = Vec::new();
    for k in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "APPDATA", "LOCALAPPDATA"] {
        if let Some(p) = env(k) {
            v.push(p);
        }
    }
    if let Some(l) = env("LOCALAPPDATA") {
        v.push(l.join("Programs"));
        // Where many games keep their data.
        if let Some(app_data) = l.parent() {
            v.push(app_data.join("LocalLow"));
        }
    }
    if let Some(a) = env("APPDATA") {
        v.push(a.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(d) = env("ProgramData") {
        v.push(d.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(u) = env("USERPROFILE") {
        v.push(u.join("Desktop"));
    }
    if let Some(p) = env("PUBLIC") {
        v.push(p.join("Desktop"));
    }
    let mut seen = Vec::new();
    v.retain(|p| {
        let k = p.to_string_lossy().to_lowercase();
        let new = !seen.contains(&k);
        seen.push(k);
        new
    });
    v
}

fn list_dir(p: &Path) -> Vec<(String, bool)> {
    let Ok(rd) = std::fs::read_dir(p) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            // Only shortcuts are interesting among loose files.
            (ft.is_dir() || name.to_ascii_lowercase().ends_with(".lnk")).then_some((name, ft.is_dir()))
        })
        .collect()
}

/// Whether `path` must never be removed (a base folder, a drive root, the user
/// profile...).
fn is_protected_path(path: &Path, bases: &[PathBuf]) -> bool {
    let lower = path.to_string_lossy().to_lowercase();
    let trimmed = lower.trim_end_matches(['\\', '/']);
    if trimmed.len() <= 3 {
        return true; // drive root
    }
    if bases.iter().any(|b| b.to_string_lossy().to_lowercase().trim_end_matches(['\\', '/']) == trimmed) {
        return true;
    }
    for k in ["SystemRoot", "windir", "USERPROFILE", "ProgramData", "PUBLIC"] {
        if let Some(v) = std::env::var_os(k) {
            if v.to_string_lossy().to_lowercase().trim_end_matches('\\') == trimmed {
                return true;
            }
        }
    }
    if let Some(win) = std::env::var_os("SystemRoot") {
        let w = win.to_string_lossy().to_lowercase();
        if trimmed.starts_with(&w) {
            return true;
        }
    }
    false
}

/// Whether it holds saved games, installed games or web sites. It is not a
/// leftover like the others then: its owner made it, or wants it for later.
fn has_own_data(dir: &Path) -> bool {
    const OWN: [&str; 8] =
        ["saves", "savegames", "savedgames", "savedata", "worlds", "minecraftworlds", "steamapps", "htdocs"];
    let inside = |d: &Path| list_dir(d).into_iter().filter(|(_, is_dir)| *is_dir).map(|(n, _)| n).collect::<Vec<_>>();
    inside(dir).iter().any(|n| {
        OWN.contains(&normalize(n).as_str()) || inside(&dir.join(n)).iter().any(|m| OWN.contains(&normalize(m).as_str()))
    })
}

/// Finds the leftovers of a program that was just uninstalled.
pub fn find(p: &Program) -> Vec<Leftover> {
    let store = p.kind == Kind::Store;
    // A Store app's own folder belongs to Windows, which removes it.
    let install_dir = p.install_location.clone().filter(|_| !store).or_else(|| {
        p.uninstall_string
            .as_deref()
            .and_then(|u| super::command::split(u, &|x: &Path| x.is_file()))
            .filter(|c| !c.exe.to_string_lossy().to_ascii_lowercase().contains("msiexec"))
            .and_then(|c| c.exe.parent().map(Path::to_path_buf))
    });
    let names = names_for(&p.name, &p.publisher, install_dir.as_deref());
    let bases = base_folders();

    let mut found: Vec<(PathBuf, Confidence)> = Vec::new();
    if let Some(dir) = &install_dir {
        if dir.is_dir() {
            // Without the final `\` that many installers write, to find repeats.
            found.push((dir.components().collect(), Confidence::High));
        }
    }
    for base in &bases {
        scan_base(base, &names, &list_dir, &mut found);
    }
    // Programs' own folders in the user profile (`.vscode`, `.minecraft`...).
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for (entry, is_dir) in list_dir(&home) {
            if let Some(c) = score(&entry, &names).filter(|_| is_dir && entry.starts_with('.')) {
                found.push((home.join(entry), c));
            }
        }
    }
    if store {
        // The name of a Store app can be as plain as "Notes": nothing found by
        // name alone is sure to be of it.
        for (_, c) in &mut found {
            *c = (*c).max(Confidence::Medium);
        }
        if let Some(dir) = p.package_full_name.as_deref().and_then(package_data) {
            found.push((dir, Confidence::High));
        }
    }
    for (path, c) in &mut found {
        if *c < Confidence::Low && path.is_dir() && has_own_data(path) {
            *c = Confidence::Low;
        }
    }
    found.retain(|(path, _)| !is_protected_path(path, &bases) && path.exists());
    // Deduplicate and drop entries inside another finding that is at least as safe.
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found.dedup_by(|a, b| a.0.to_string_lossy().eq_ignore_ascii_case(&b.0.to_string_lossy()));
    let snapshot = found.clone();
    found.retain(|(path, conf)| {
        !snapshot.iter().any(|(other, oc)| other != path && path.starts_with(other) && *oc <= *conf)
    });

    let mut out: Vec<Leftover> = found
        .into_iter()
        .map(|(path, confidence)| {
            let size = if path.is_dir() {
                super::folder_size(&path)
            } else {
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            };
            Leftover { target: Target::Path(path), confidence, size, program: p.name.clone() }
        })
        .collect();

    #[cfg(windows)]
    out.extend(win::registry_leftovers(&names, &p.name).into_iter().map(|mut l| {
        if store {
            l.confidence = l.confidence.max(Confidence::Medium);
        }
        l
    }));

    out.sort_by(|a, b| a.confidence.cmp(&b.confidence).then(b.size.cmp(&a.size)));
    out
}

/// `Name_1.2.3.4_x64__publisher` keeps its data in `Packages\Name_publisher`.
fn package_family(full_name: &str) -> Option<String> {
    let name = full_name.split('_').next().filter(|n| !n.is_empty())?;
    let publisher = full_name.rsplit('_').next().filter(|p| p.len() == 13)?;
    Some(format!("{name}_{publisher}"))
}

/// The data folder of a Store app, when Windows left it there.
fn package_data(full_name: &str) -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(local.join("Packages").join(package_family(full_name)?)).filter(|d| d.is_dir())
}

/// Forced uninstall (for a program whose uninstaller is missing or fails):
/// its leftovers plus its own entry in the list of installed programs, so it
/// disappears from Windows' list too.
pub fn forced(p: &Program) -> Vec<Leftover> {
    let mut out = find(p);
    if let Some(r) = &p.reg {
        out.insert(
            0,
            Leftover {
                target: Target::Registry {
                    machine: r.machine,
                    wow64: r.wow64,
                    key: format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}", r.key_name),
                },
                confidence: Confidence::High,
                size: 0,
                program: p.name.clone(),
            },
        );
    }
    out
}

/// Removes the given leftovers. Returns how many were removed and the errors.
pub fn remove(items: &[Leftover], backup_dir: &Path) -> (usize, Vec<String>) {
    let mut ok = 0;
    let mut errors = Vec::new();
    // Paths: children before parents is not needed with the Recycle Bin, but
    // already-removed parents make children disappear, so skip missing ones.
    let paths: Vec<PathBuf> = items
        .iter()
        .filter_map(|l| match &l.target {
            Target::Path(p) if p.exists() => Some(p.clone()),
            _ => None,
        })
        .collect();
    for p in &paths {
        if !p.exists() {
            ok += 1;
            continue;
        }
        match crate::sys::recycle(std::slice::from_ref(p)) {
            Ok(()) => ok += 1,
            Err(e) => errors.push(format!("{}: {e}", p.display())),
        }
    }
    #[cfg(windows)]
    for (i, l) in items.iter().enumerate() {
        if let Target::Registry { machine, wow64, key } = &l.target {
            match win::delete_key(*machine, *wow64, key, &backup_dir.join(format!("key-{i}.reg"))) {
                Ok(()) => ok += 1,
                Err(e) => errors.push(format!("{}: {e}", l.display())),
            }
        }
    }
    #[cfg(not(windows))]
    let _ = backup_dir;
    (ok, errors)
}

#[cfg(windows)]
mod win {
    use super::{score, Confidence, Leftover, Names, Target, PROTECTED};
    use std::path::Path;
    use winreg::enums::*;
    use winreg::RegKey;

    fn hive(machine: bool) -> RegKey {
        RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
    }

    fn flag(wow64: bool) -> u32 {
        if wow64 {
            KEY_WOW64_32KEY
        } else {
            KEY_WOW64_64KEY
        }
    }

    pub fn registry_leftovers(names: &Names, program: &str) -> Vec<Leftover> {
        let mut out = Vec::new();
        for (machine, wow64) in [(false, false), (true, false), (true, true)] {
            let Ok(software) = hive(machine).open_subkey_with_flags("Software", KEY_READ | flag(wow64)) else {
                continue;
            };
            let mut push = |key: String, confidence: Confidence| {
                if !out.iter().any(|l: &Leftover| matches!(&l.target, Target::Registry { key: k, machine: m, .. } if k.eq_ignore_ascii_case(&key) && *m == machine))
                {
                    out.push(Leftover {
                        target: Target::Registry { machine, wow64, key },
                        confidence,
                        size: 0,
                        program: program.to_string(),
                    });
                }
            };
            for name in software.enum_keys().flatten() {
                if let Some(c) = score(&name, names) {
                    push(format!(r"Software\{name}"), c);
                    continue;
                }
                let n = super::normalize(&name);
                if names.publisher.as_deref() == Some(n.as_str()) {
                    let Ok(pk) = software.open_subkey_with_flags(&name, KEY_READ | flag(wow64)) else { continue };
                    let children: Vec<String> = pk.enum_keys().flatten().collect();
                    let mut matched = 0;
                    for child in &children {
                        if let Some(c) = score(child, names) {
                            push(format!(r"Software\{name}\{child}"), c);
                            matched += 1;
                        }
                    }
                    let has_values = pk.enum_values().next().is_some();
                    if matched == children.len() && !has_values && !PROTECTED.contains(&n.as_str()) {
                        push(format!(r"Software\{name}"), Confidence::Medium);
                    }
                }
            }
        }
        out
    }

    /// Exports the key to a `.reg` file, then deletes it.
    pub fn delete_key(machine: bool, wow64: bool, key: &str, backup: &Path) -> std::io::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Some(dir) = backup.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let full = format!("{}\\{key}", if machine { "HKLM" } else { "HKCU" });
        let status = std::process::Command::new("reg.exe")
            .args(["export", &full])
            .arg(backup)
            .args(["/y", if wow64 { "/reg:32" } else { "/reg:64" }])
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other("backup failed"));
        }
        let (parent, leaf) = key.rsplit_once('\\').ok_or_else(|| std::io::Error::other("invalid key"))?;
        let parent_key = hive(machine).open_subkey_with_flags(parent, KEY_ALL_ACCESS | flag(wow64))?;
        parent_key.delete_subkey_all(leaf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_variants() {
        let n = names_for("Mozilla Firefox (x64 es-ES)", "Mozilla", None);
        assert!(n.exact.contains(&"mozillafirefox".to_string()));
        assert!(n.exact.contains(&"firefox".to_string()));
        assert_eq!(n.publisher.as_deref(), Some("mozilla"));
        let n = names_for("7-Zip 24.08 (x64)", "Igor Pavlov", None);
        assert!(n.exact.contains(&"7zip".to_string()));
        let n = names_for("Steam", "Valve Corporation", Some(Path::new("C:\\Program Files (x86)\\Steam")));
        assert_eq!(n.publisher.as_deref(), Some("valve"));
        assert_eq!(n.exact, vec!["steam".to_string()]);
    }

    #[test]
    fn scoring() {
        let n = names_for("Mozilla Firefox (x64 es-ES)", "Mozilla", None);
        assert_eq!(score("Mozilla Firefox", &n), Some(Confidence::High));
        assert_eq!(score("Firefox.lnk", &n), Some(Confidence::High));
        assert_eq!(score("Mozilla", &n), None);
        assert_eq!(score("Microsoft", &n), None);
        assert_eq!(score("Firefox Developer Edition", &n), Some(Confidence::Low));
        assert_eq!(score("Fire", &n), None);
    }

    #[test]
    fn data_under_a_shorter_name() {
        let n = names_for("Minecraft Launcher", "Mojang", None);
        assert_eq!(score("Minecraft Launcher", &n), Some(Confidence::High));
        assert_eq!(score(".minecraft", &n), Some(Confidence::Low));
        // The games are in there: only for the user to decide.
        let n = names_for("Epic Games Launcher", "Epic Games, Inc.", None);
        assert_eq!(score("Epic Games", &n), Some(Confidence::Low));
    }

    #[test]
    fn own_data_is_noticed() {
        let dir = std::env::temp_dir().join(format!("gz-clean-saves-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        assert!(!has_own_data(&dir));
        std::fs::create_dir_all(dir.join("game").join("saves")).unwrap();
        assert!(has_own_data(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn package_families() {
        assert_eq!(
            package_family("Microsoft.4297127D64EC6_1.1.0.0_x64__8wekyb3d8bbwe").as_deref(),
            Some("Microsoft.4297127D64EC6_8wekyb3d8bbwe")
        );
        assert_eq!(package_family("odd"), None);
    }

    #[test]
    fn publisher_folder() {
        let n = names_for("Firefox", "Mozilla", None);
        let base = Path::new("base");
        let fake = |p: &Path| -> Vec<(String, bool)> {
            if p == base {
                vec![("Mozilla".into(), true), ("Other".into(), true)]
            } else if p == base.join("Mozilla") {
                vec![("Firefox".into(), true)]
            } else {
                vec![]
            }
        };
        let mut out = Vec::new();
        scan_base(base, &n, &fake, &mut out);
        assert!(out.contains(&(base.join("Mozilla").join("Firefox"), Confidence::High)));
        assert!(out.contains(&(base.join("Mozilla"), Confidence::Medium)));
        assert_eq!(out.len(), 2);
    }
}
