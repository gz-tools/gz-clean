//! Tiny runtime translation helper for strings produced in Rust code.
//!
//! Static UI labels live in the `.slint` files (`@tr(...)`) and are translated
//! through the bundled gettext catalogs in `lang/`. Strings that are built in
//! Rust (status messages, cleaner names, errors...) use [`tx`], which picks the
//! English or Spanish variant according to the active language.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En = 0,
    Es = 1,
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == Lang::Es as u8 {
        Lang::Es
    } else {
        Lang::En
    }
}

/// Language of the operating system, falling back to English.
pub fn system_lang() -> Lang {
    match sys_locale::get_locale() {
        Some(l) if l.to_ascii_lowercase().starts_with("es") => Lang::Es,
        _ => Lang::En,
    }
}

/// Returns `en` or `es` depending on the active language.
pub fn tx(en: &'static str, es: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        Lang::Es => es,
    }
}
