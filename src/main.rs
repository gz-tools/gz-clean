//! gz-clean: a fast, lightweight disk space analyzer, cleaner and program
//! uninstaller for Windows.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Parts of the code (MFT reader, registry) are only used on Windows.
#![cfg_attr(not(windows), allow(dead_code))]

mod app;
mod cleaner;
mod dupes;
mod fmt;
mod i18n;
mod programs;
mod scan;
mod settings;
mod startup;
mod sunburst;
mod sys;
mod tree;
mod update;

slint::include_modules!();

fn main() {
    if let Err(e) = app::run() {
        eprintln!("gz-clean could not start: {e}");
        std::process::exit(1);
    }
}
