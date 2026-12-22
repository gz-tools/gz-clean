//! Keeps gz-clean up to date: looks for a new release when the app opens and
//! every 6 hours (and when asked in Settings), downloads it in the background
//! and installs it as soon as nothing is running, then opens again.

use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, Timer, TimerMode};

use super::bird;
use crate::update::{self, Release};
use crate::{AppWindow, Bird, Nav, Updates, Voice};

const FIRST_LOOK: Duration = Duration::from_secs(8);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE_POLL: Duration = Duration::from_secs(3);
/// Time to read the bird's goodbye before the app closes.
const GOODBYE: Duration = Duration::from_millis(1800);

#[derive(Default)]
struct State {
    first: Timer,
    every: Timer,
    idle: Timer,
    goodbye: Timer,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Automatic looks happen in release builds (what people run), or when asked
/// with `GZ_CLEAN_AUTOUPDATE=1` to try them out.
fn automatic() -> bool {
    !cfg!(debug_assertions) || std::env::var("GZ_CLEAN_AUTOUPDATE").is_ok_and(|v| v == "1")
}

pub fn init(app: &AppWindow) {
    update::tidy();
    let w = app.as_weak();
    app.global::<Updates>().on_check(move || {
        if let Some(app) = w.upgrade() {
            look(&app, true);
        }
    });
    if !automatic() {
        return;
    }
    let w = app.as_weak();
    let w2 = app.as_weak();
    with(|s| {
        s.first.start(TimerMode::SingleShot, FIRST_LOOK, move || {
            if let Some(app) = w.upgrade() {
                look(&app, false);
            }
        });
        s.every.start(TimerMode::Repeated, EVERY, move || {
            if let Some(app) = w2.upgrade() {
                look(&app, false);
            }
        });
    });
}

/// Looks for a new version. `asked`: from the Settings button, so errors and
/// "you have the latest" are shown; automatic looks fail quietly.
fn look(app: &AppWindow, asked: bool) {
    let g = app.global::<Updates>();
    if matches!(g.get_state(), 1 | 3 | 4) {
        return;
    }
    let before = g.get_state();
    g.set_state(1);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let found = update::check();
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Updates>();
            match found {
                Ok(Some(rel)) => fetch(&app, rel),
                Ok(None) => g.set_state(2),
                Err(e) if asked => {
                    g.set_detail(e.into());
                    g.set_state(5);
                }
                Err(_) => g.set_state(before),
            }
        });
    });
}

fn fetch(app: &AppWindow, rel: Release) {
    let g = app.global::<Updates>();
    g.set_detail(rel.version.clone().into());
    g.set_progress(0.0);
    g.set_state(3);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let last = std::sync::Mutex::new(0.0f32);
        let w2 = w.clone();
        let got = update::download(&rel, &update::download_dir(), &|p| {
            // A few UI updates are enough.
            let mut l = last.lock().unwrap();
            if p - *l >= 0.02 || p >= 1.0 {
                *l = p;
                let _ = w2.upgrade_in_event_loop(move |app| app.global::<Updates>().set_progress(p));
            }
        });
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Updates>();
            match got {
                Ok(file) => {
                    g.set_state(4);
                    install_when_idle(&app, file, rel.version);
                }
                Err(e) => {
                    g.set_detail(e.into());
                    g.set_state(5);
                }
            }
        });
    });
}

/// Never in the middle of a clean, an uninstall or a scan, nor while the
/// leftovers of an uninstall are waiting for an answer: waits until the bird
/// has nothing to do.
fn install_when_idle(app: &AppWindow, file: std::path::PathBuf, version: String) {
    let w = app.as_weak();
    with(|s| {
        s.idle.start(TimerMode::Repeated, IDLE_POLL, move || {
            let Some(app) = w.upgrade() else { return };
            let voice = app.global::<Voice>();
            if voice.invoke_busy() || voice.invoke_reviewing() || app.global::<Bird>().get_foraging() || app.global::<Bird>().get_finale() {
                return;
            }
            with(|s| s.idle.stop());
            let page = app.global::<Nav>().get_page();
            bird::quip(&app, page, goodbye(&version));
            let file = file.clone();
            let w = app.as_weak();
            with(|s| {
                s.goodbye.start(TimerMode::SingleShot, GOODBYE, move || {
                    let Some(app) = w.upgrade() else { return };
                    match update::apply(&file, update::flavor()) {
                        Ok(()) => {
                            let _ = slint::quit_event_loop();
                        }
                        Err(e) => {
                            let g = app.global::<Updates>();
                            g.set_detail(e.into());
                            g.set_state(6);
                        }
                    }
                })
            });
        })
    });
}

fn goodbye(version: &str) -> String {
    match crate::i18n::lang() {
        crate::i18n::Lang::Es => format!("¡Versión {version}! Me pongo al día…"),
        crate::i18n::Lang::En => format!("Version {version}! Catching up…"),
    }
}
