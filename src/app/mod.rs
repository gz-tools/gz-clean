//! Glue between the Slint UI and the rest of the program.
//!
//! Each page has a controller module. Controllers keep their state in a
//! thread-local on the UI thread; heavy work runs on worker threads, which hand
//! results back with `upgrade_in_event_loop`.

pub(crate) mod bird;
mod clean;
mod dupes;
mod programs;
mod space;
mod startup;
mod update;

use std::cell::Cell;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::i18n::{self, Lang};
use crate::settings::Settings as Prefs;
use slint::language::ColorScheme;

use crate::{AppWindow, Nav, Palette, Settings, Theme};

thread_local! {
    static VISITED: Cell<[bool; 6]> = const { Cell::new([false; 6]) };
}

pub fn run() -> Result<(), slint::PlatformError> {
    let prefs = Prefs::load();
    let app = AppWindow::new()?;

    apply_language(&app, prefs.language);
    let s = app.global::<Settings>();
    s.set_language(prefs.language);
    s.set_theme(prefs.theme);
    s.set_restore_point(prefs.restore_point);
    s.set_quiet_uninstall(prefs.quiet_uninstall);
    s.set_version(env!("CARGO_PKG_VERSION").into());
    s.set_admin(crate::sys::is_admin());
    apply_theme(&app);

    bird::init(&app);
    space::init(&app);
    clean::init(&app);
    programs::init(&app);
    startup::init(&app);
    dupes::init(&app);
    update::init(&app);

    let weak = app.as_weak();
    s.on_changed(move || {
        let Some(app) = weak.upgrade() else { return };
        let s = app.global::<Settings>();
        let prefs = Prefs {
            language: s.get_language(),
            theme: s.get_theme(),
            restore_point: s.get_restore_point(),
            quiet_uninstall: s.get_quiet_uninstall(),
        };
        prefs.save();
        let before = i18n::lang();
        apply_language(&app, prefs.language);
        if i18n::lang() != before {
            relocalize(&app);
        }
        apply_theme(&app);
    });
    s.on_open_url(|url| crate::sys::open_url(&url));

    let weak = app.as_weak();
    app.global::<Nav>().on_page_changed(move |page| {
        let Some(app) = weak.upgrade() else { return };
        let first = VISITED.with(|v| {
            let mut seen = v.get();
            let first = !seen[page as usize];
            seen[page as usize] = true;
            v.set(seen);
            first
        });
        if page == 0 {
            space::entered(&app);
        }
        if first {
            match page {
                1 => clean::analyze(&app),
                2 => programs::load(&app),
                3 => startup::load(&app),
                _ => {}
            }
        }
    });

    // Follow Windows' light/dark switch while the app is open.
    let weak = app.as_weak();
    let theme_timer = slint::Timer::default();
    theme_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), move || {
        if let Some(app) = weak.upgrade() {
            if app.global::<Settings>().get_theme() == 0 {
                apply_theme(&app);
            }
        }
    });

    // The window only exists once the event loop is running: tint its title
    // bar as soon as Windows hands out the handle (and give up after 3 s).
    let weak = app.as_weak();
    let title_timer = std::rc::Rc::new(slint::Timer::default());
    let me = std::rc::Rc::downgrade(&title_timer);
    let mut tries = 0;
    title_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(30), move || {
        tries += 1;
        let done = weak.upgrade().is_none_or(|app| tint_title_bar(&app));
        if done || tries > 100 {
            if let Some(t) = me.upgrade() {
                t.stop();
            }
        }
    });

    app.run()
}

/// The title bar takes the lilac of the sidebar and the perch, with ink text,
/// so the frame around the page is one piece. Returns whether it was done.
fn tint_title_bar(app: &AppWindow) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = app.window().window_handle();
    let Ok(raw) = HasWindowHandle::window_handle(&handle) else { return false };
    match raw.as_raw() {
        RawWindowHandle::Win32(h) => {
            let lilac = app.global::<Theme>().get_lilac();
            let ink = app.global::<Theme>().get_ink();
            crate::sys::tint_title_bar(
                h.hwnd.get(),
                (lilac.red(), lilac.green(), lilac.blue()),
                (ink.red(), ink.green(), ink.blue()),
            );
            true
        }
        _ => true,
    }
}

fn apply_language(app: &AppWindow, setting: i32) {
    let lang = match setting {
        1 => Lang::Es,
        2 => Lang::En,
        _ => i18n::system_lang(),
    };
    i18n::set_lang(lang);
    let _ = app; // translations are global to the Slint context
    let _ = slint::select_bundled_translation(match lang {
        Lang::Es => "es",
        Lang::En => "",
    });
}

/// Rebuilds every text that Rust produced, after the language changed.
fn relocalize(app: &AppWindow) {
    space::relocalize(app);
    clean::relocalize(app);
    programs::relocalize(app);
    startup::relocalize(app);
    dupes::relocalize(app);
}

fn apply_theme(app: &AppWindow) {
    let dark = match app.global::<Settings>().get_theme() {
        1 => false,
        2 => true,
        _ => system_prefers_dark(),
    };
    let theme = app.global::<Theme>();
    if theme.get_dark() != dark || !THEME_SET.with(Cell::get) {
        THEME_SET.with(|t| t.set(true));
        theme.set_dark(dark);
        app.global::<Palette>().set_color_scheme(if dark { ColorScheme::Dark } else { ColorScheme::Light });
        space::recolor(app);
    }
}

thread_local! {
    static THEME_SET: Cell<bool> = const { Cell::new(false) };
}

/// Windows stores the app mode in `AppsUseLightTheme` (0 = dark).
fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
            .map(|v| v == 0)
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::env::var("GZ_CLEAN_DARK").is_ok_and(|v| v == "1")
    }
}

// ---- small helpers shared by the controllers --------------------------------

pub(crate) fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// Replaces one row of a model, if it exists.
pub(crate) fn set_row<T: Clone + 'static>(m: &ModelRc<T>, row: usize, f: impl FnOnce(&mut T)) {
    if let Some(mut item) = m.row_data(row) {
        f(&mut item);
        m.set_row_data(row, item);
    }
}

pub(crate) fn rgb((r, g, b): (u8, u8, u8)) -> slint::Color {
    slint::Color::from_rgb_u8(r, g, b)
}

/// Stable, pleasant color for a name (used for letter avatars). Hues run from
/// blue through lilac and pink to orange, never green, like the rest of the app.
pub(crate) fn name_color(name: &str) -> slint::Color {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let hue = (200 + h % 200) % 360;
    rgb(crate::sunburst::hsl_to_rgb(hue as f32, 0.45, 0.48))
}

pub(crate) fn initial(name: &str) -> slint::SharedString {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default().into()
}

pub(crate) fn icon_image(icon: &crate::sys::IconData) -> slint::Image {
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&icon.rgba, icon.width, icon.height);
    slint::Image::from_rgba8(buf)
}
