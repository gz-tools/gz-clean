//! The vulture's moods that depend on time or on how a job ended: naps,
//! cheers, nerves, bites and Windows' "Animation effects" setting.
//!
//! What the bird says in every state lives in `ui/bird.slint` (`Voice`); Rust
//! only adds the sentences that need a result ("3.2 GB less! Yum") and an
//! error's "That's not for eating".

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Timer, TimerMode};

use crate::i18n::tx;
use crate::{AppWindow, Bird, Nav, Voice};

/// Pages, as in `Nav.page`.
pub const SPACE: i32 = 0;
pub const CLEAN: i32 = 1;
pub const PROGRAMS: i32 = 2;
pub const STARTUP: i32 = 3;
pub const DUPES: i32 = 4;

/// Time the bird needs to fly to the next leftover and land, and to peck it.
pub const HOP: Duration = Duration::from_millis(760);
pub const PECK: Duration = Duration::from_millis(380);

const NAP_AFTER: Duration = Duration::from_secs(60);
const QUIP_FOR: Duration = Duration::from_secs(8);
const NERVES_FOR: Duration = Duration::from_millis(1400);
const CHEW_EVERY: Duration = Duration::from_millis(620);
const FULL_CROP: f32 = 1.75;

static CALM: AtomicBool = AtomicBool::new(false);

struct State {
    last_stir: Instant,
    quip_timer: Timer,
    nerves_timer: Timer,
    chew_timer: Timer,
    cheer_timer: Timer,
    // Keeps the nap/calm check alive.
    _clock: Timer,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Whether gestures should be skipped (Windows' animation effects are off).
/// Worker threads read it to decide whether to wait for the bird.
pub fn calm() -> bool {
    CALM.load(Ordering::Relaxed)
}

pub fn init(app: &AppWindow) {
    update_calm(app);

    let w = app.as_weak();
    app.global::<Bird>().on_stirred(move || {
        with(|s| s.last_stir = Instant::now());
        if let Some(app) = w.upgrade() {
            let b = app.global::<Bird>();
            if b.get_asleep() {
                b.set_asleep(false);
            }
        }
    });

    // Once a second: fall asleep after a minute without anybody touching
    // anything (never in the middle of a job) and follow the animation setting.
    let w = app.as_weak();
    let clock = Timer::default();
    let mut ticks = 0u32;
    clock.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let Some(app) = w.upgrade() else { return };
        ticks = ticks.wrapping_add(1);
        if ticks.is_multiple_of(5) {
            update_calm(&app);
        }
        let busy = app.global::<Voice>().invoke_busy() || app.global::<Bird>().get_foraging();
        let idle = with(|s| {
            if busy {
                s.last_stir = Instant::now();
            }
            s.last_stir.elapsed()
        })
        .unwrap_or_default();
        let b = app.global::<Bird>();
        if idle >= NAP_AFTER && !b.get_asleep() {
            b.set_asleep(true);
        }
    });

    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            last_stir: Instant::now(),
            quip_timer: Timer::default(),
            nerves_timer: Timer::default(),
            chew_timer: Timer::default(),
            cheer_timer: Timer::default(),
            _clock: clock,
        })
    });
}

fn update_calm(app: &AppWindow) {
    let calm = system_prefers_calm();
    CALM.store(calm, Ordering::Relaxed);
    let b = app.global::<Bird>();
    if b.get_calm() != calm {
        b.set_calm(calm);
    }
}

/// Windows' "Animation effects" switch (Settings › Accessibility › Visual effects).
fn system_prefers_calm() -> bool {
    #[cfg(windows)]
    {
        use windows::core::BOOL;
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };
        let mut on = BOOL(1);
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(&mut on as *mut BOOL as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        ok.is_ok() && !on.as_bool()
    }
    #[cfg(not(windows))]
    {
        std::env::var("GZ_CLEAN_CALM").is_ok_and(|v| v == "1")
    }
}

/// The bird says `text` on `page` for a few seconds, then goes back to
/// describing the page.
pub fn quip(app: &AppWindow, page: i32, text: impl Into<slint::SharedString>) {
    let b = app.global::<Bird>();
    b.set_quip(text.into());
    b.set_quip_page(page);
    let w = app.as_weak();
    with(|s| {
        s.quip_timer.start(TimerMode::SingleShot, QUIP_FOR, move || {
            if let Some(app) = w.upgrade() {
                app.global::<Bird>().set_quip("".into());
            }
        })
    });
}

/// New work started on `page`: forget what the bird said about the last one.
pub fn quiet(app: &AppWindow, page: i32) {
    let b = app.global::<Bird>();
    if b.get_quip_page() == page {
        b.set_quip("".into());
    }
}

/// A double hop of joy, with a sentence.
pub fn cheer(app: &AppWindow, page: i32, text: impl Into<slint::SharedString>) {
    quip(app, page, text);
    let b = app.global::<Bird>();
    b.set_cheers(b.get_cheers() + 1);
}

/// Something could not be eaten: shiver for a moment.
pub fn flutter(app: &AppWindow, page: i32) {
    quip(app, page, tx("That's not for eating", "Eso no se come"));
    app.global::<Bird>().set_nervous(true);
    let w = app.as_weak();
    with(|s| {
        s.nerves_timer.start(TimerMode::SingleShot, NERVES_FOR, move || {
            if let Some(app) = w.upgrade() {
                app.global::<Bird>().set_nervous(false);
            }
        })
    });
}

/// "3.2 GB less! Yum"
pub fn ate(size: &str) -> String {
    match crate::i18n::lang() {
        crate::i18n::Lang::Es => format!("¡{size} menos! Qué rico"),
        crate::i18n::Lang::En => format!("{size} less! Yum"),
    }
}

// ---- eating in place (one batch: trash, duplicates, leftovers) ---------------

/// Starts chewing on the perch: a peck every 620 ms, the crop a little fuller each time.
pub fn chew(app: &AppWindow) {
    quiet_all(app);
    let b = app.global::<Bird>();
    b.set_crop(1.0);
    if calm() {
        return;
    }
    let w = app.as_weak();
    let bite = move || {
        if let Some(app) = w.upgrade() {
            let b = app.global::<Bird>();
            b.set_bites(b.get_bites() + 1);
            b.set_crop((b.get_crop() + 0.12).min(FULL_CROP));
        }
    };
    bite();
    with(|s| s.chew_timer.start(TimerMode::Repeated, CHEW_EVERY, bite));
}

/// Stops chewing: the gulp (crop back to size), then a cheer, or nerves. A
/// `big` job ends with the finale instead of the cheer.
pub fn swallow(app: &AppWindow, page: i32, ok: Option<String>, big: bool) {
    with(|s| s.chew_timer.stop());
    if let Some(text) = ok.as_ref().filter(|_| big && can_finish(app, page)) {
        return finale(app, page, text);
    }
    app.global::<Bird>().set_crop(1.0);
    match ok {
        Some(text) if calm() => cheer(app, page, text),
        Some(text) => {
            // The cheer comes right after the gulp.
            quip(app, page, text);
            let w = app.as_weak();
            with(|s| {
                s.cheer_timer.start(TimerMode::SingleShot, Duration::from_millis(260), move || {
                    if let Some(app) = w.upgrade() {
                        let b = app.global::<Bird>();
                        b.set_cheers(b.get_cheers() + 1);
                    }
                })
            });
        }
        None => flutter(app, page),
    }
}

fn quiet_all(app: &AppWindow) {
    app.global::<Bird>().set_quip("".into());
}

// ---- foraging: hopping from leftover to leftover (Clean, Programs) ----------

/// The bird leaves the perch to eat `count` things on `page`.
pub fn forage(app: &AppWindow, page: i32) {
    quiet_all(app);
    let b = app.global::<Bird>();
    b.set_crop(1.0);
    b.set_morsel("".into());
    b.set_target_x(-1.0);
    b.set_forage_page(page);
    b.set_foraging(!calm());
}

/// One bite: a peck, the morsel flies into the beak and the crop swells.
pub fn bite(app: &AppWindow, count: usize, morsel: &str) {
    let b = app.global::<Bird>();
    b.set_morsel(morsel.into());
    b.set_bites(b.get_bites() + 1);
    let step = (FULL_CROP - 1.0) / count.max(1) as f32;
    b.set_crop((b.get_crop() + step).min(FULL_CROP));
}

/// Done: with a `text`, the finale (or a jump for joy, if the user is looking
/// at another page); `None`, when there is nothing to celebrate, just flies
/// home and keeps the page's voice.
pub fn come_home(app: &AppWindow, page: i32, text: Option<String>) {
    let b = app.global::<Bird>();
    match text {
        Some(text) if can_finish(app, page) => finale(app, page, &text),
        Some(text) => {
            b.set_crop(1.0);
            cheer(app, page, text);
        }
        None => b.set_crop(1.0),
    }
    b.set_foraging(false);
}

// ---- the finale -------------------------------------------------------------

/// Only when it can be seen: animations on, and the user still on that page.
fn can_finish(app: &AppWindow, page: i32) -> bool {
    !calm() && app.global::<Nav>().get_page() == page
}

/// The bird takes over the window with the crop full, gulps and says `text`
/// (`ui/stage.slint` times it and ends it). The perch repeats it afterwards.
fn finale(app: &AppWindow, page: i32, text: &str) {
    quip(app, page, text);
    let b = app.global::<Bird>();
    b.set_crop(FULL_CROP);
    b.set_finale_text(text.into());
    b.set_finale(true);
}

/// Sleeps on a worker thread so the bird can keep up: it never makes the
/// work slower than `at_least` in total, and never waits when calm.
pub fn pace(started: Instant, at_least: Duration) {
    if calm() {
        return;
    }
    if let Some(rest) = at_least.checked_sub(started.elapsed()) {
        std::thread::sleep(rest);
    }
}
