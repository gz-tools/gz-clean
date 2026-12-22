//! Runs uninstallers one after another.

use std::path::Path;
use std::time::{Duration, Instant};

use super::{command, still_installed, Kind, Program};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The program is gone.
    Removed,
    /// The uninstaller finished but the program is still registered (the user
    /// cancelled the wizard, or a reboot is needed).
    StillInstalled,
    Failed(String),
    /// There is no uninstaller to run (it was deleted by hand, for example).
    NoUninstaller,
}

/// Whether its uninstaller is no longer on the disk, so that running it can
/// only fail. Commands without a full path (`msiexec`, `rundll32`) are fine.
pub fn is_broken(p: &Program) -> bool {
    if p.kind == Kind::Store || p.msi_product_code.is_some() {
        return false;
    }
    let is_file = |path: &Path| path.is_file();
    let gone = |cmd: &Option<String>| {
        cmd.as_deref()
            .and_then(|c| command::split(&crate::sys::expand_env(c), &is_file))
            .is_none_or(|c| c.exe.is_absolute() && !is_file(&c.exe))
    };
    gone(&p.uninstall_string) && gone(&p.quiet_uninstall_string)
}

/// Opens the program's own installer to change or repair it.
pub fn modify(p: &Program) -> std::io::Result<()> {
    let cmd = p.modify_command.as_deref().and_then(|m| command::split(m, &|path: &Path| path.is_file()));
    let cmd = cmd.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    let mut run = std::process::Command::new(&cmd.exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        run.raw_arg(&cmd.args);
    }
    run.spawn().map(|_| ())
}

/// Uninstalls one program and waits for it to finish.
pub fn run(p: &Program, quiet: bool) -> Outcome {
    match p.kind {
        Kind::Store => run_store(p),
        Kind::Desktop => run_desktop(p, quiet),
    }
}

#[cfg(windows)]
fn run_store(p: &Program) -> Outcome {
    let Some(full) = &p.package_full_name else { return Outcome::Failed("missing package name".into()) };
    match super::store::remove(full) {
        Ok(()) => Outcome::Removed,
        Err(e) => Outcome::Failed(e),
    }
}

#[cfg(not(windows))]
fn run_store(_p: &Program) -> Outcome {
    std::thread::sleep(Duration::from_millis(800));
    Outcome::Removed
}

fn run_desktop(p: &Program, quiet: bool) -> Outcome {
    #[cfg(windows)]
    if is_broken(p) {
        return Outcome::NoUninstaller;
    }
    // Demo data (non-Windows): one program with its uninstaller gone and one
    // whose uninstaller fails, to see the forced removal.
    #[cfg(not(windows))]
    if p.name.starts_with("Zoom") {
        return Outcome::NoUninstaller;
    } else if p.name.starts_with("WinRAR") {
        std::thread::sleep(Duration::from_millis(600));
        return Outcome::Failed("exit code 2".into());
    }
    let Some(plan) = command::plan(
        p.uninstall_string.as_deref(),
        p.quiet_uninstall_string.as_deref(),
        p.msi_product_code.as_deref(),
        quiet,
        &|path: &Path| path.is_file(),
        &command::read_head,
    ) else {
        return Outcome::NoUninstaller;
    };

    #[cfg(windows)]
    let status = {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new(&plan.exe);
        cmd.raw_arg(&plan.args);
        if let Some(dir) = plan.exe.parent().filter(|d| d.is_dir()) {
            cmd.current_dir(dir);
        }
        cmd.status()
    };
    #[cfg(not(windows))]
    let status: std::io::Result<()> = {
        let _ = &plan;
        std::thread::sleep(Duration::from_millis(1200));
        Ok(())
    };

    if let Err(e) = status {
        return Outcome::Failed(e.to_string());
    }
    // Some uninstallers hand over to a child process and exit at once, or
    // remove their registry entry a little after finishing. Give them time.
    let deadline = Instant::now() + Duration::from_secs(if plan.silent { 20 } else { 8 });
    while still_installed(p) {
        if Instant::now() >= deadline {
            return Outcome::StillInstalled;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Outcome::Removed
}
