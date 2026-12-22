//! "Clean up" page.

use std::cell::RefCell;

use slint::{ComponentHandle, Model};

use super::{bird, model, set_row};
use crate::cleaner::{self, Id, ALL};
use crate::i18n::tx;
use crate::{fmt, AppWindow, Clean, CleanItem};

/// Bites the vulture takes from each egg.
const NIBBLES: i32 = 3;
/// How long the ticks stay on the eaten eggs before the icons come back.
const HATCH_AFTER: std::time::Duration = std::time::Duration::from_millis(1600);

#[derive(Default)]
struct State {
    sizes: Vec<Option<u64>>,
    checked: Vec<bool>,
    // Turns the eggs back into icons once the cleaning is over.
    hatch: slint::Timer,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        sizes: vec![None; ALL.len()],
        checked: ALL.iter().map(|id| id.default_checked()).collect(),
        hatch: slint::Timer::default(),
    });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(app: &AppWindow) {
    rebuild(app);
    let g = app.global::<Clean>();
    let w = app.as_weak();
    g.on_analyze(move || {
        if let Some(app) = w.upgrade() {
            analyze(&app);
        }
    });
    let w = app.as_weak();
    g.on_toggle(move |i| {
        let Some(app) = w.upgrade() else { return };
        let checked = with(|s| {
            let c = s.checked.get_mut(i as usize)?;
            *c = !*c;
            Some(*c)
        });
        if let Some(c) = checked {
            set_row(&app.global::<Clean>().get_items(), i as usize, |it| it.checked = c);
            update_total(&app);
        }
    });
    let w = app.as_weak();
    g.on_clean(move || {
        if let Some(app) = w.upgrade() {
            clean(&app);
        }
    });
    let w = app.as_weak();
    g.on_dismiss_message(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Clean>().set_message("".into());
        }
    });
}

fn rebuild(app: &AppWindow) {
    let items: Vec<CleanItem> = with(|s| {
        ALL.iter()
            .enumerate()
            .map(|(i, id)| CleanItem {
                name: id.name().into(),
                description: id.description().into(),
                size: s.sizes[i].map(fmt::size).unwrap_or_default().into(),
                bytes: s.sizes[i].unwrap_or(0) as f32,
                icon: id.icon(),
                checked: s.checked[i],
                measured: s.sizes[i].is_some(),
                busy: false,
                egg: false,
                nibbles: 0,
            })
            .collect()
    });
    app.global::<Clean>().set_items(model(items));
    update_total(app);
}

fn update_total(app: &AppWindow) {
    let total: u64 = with(|s| s.sizes.iter().zip(&s.checked).filter(|(_, c)| **c).map(|(s, _)| s.unwrap_or(0)).sum());
    let chosen = |id: Id| {
        with(|s| ALL.iter().enumerate().any(|(i, other)| *other == id && s.checked[i] && s.sizes[i].unwrap_or(0) > 0))
    };
    let g = app.global::<Clean>();
    g.set_total(fmt::size(total).into());
    g.set_can_clean(total > 0);
    g.set_any_found(with(|s| s.sizes.iter().flatten().any(|&n| n > 0)));
    g.set_has_browsers(chosen(Id::BrowserCache));
    g.set_has_downloads(chosen(Id::OldDownloads));
}

pub fn analyze(app: &AppWindow) {
    let g = app.global::<Clean>();
    if g.get_state() == 1 || g.get_state() == 3 {
        return;
    }
    g.set_state(1);
    g.set_message("".into());
    bird::quiet(app, bird::CLEAN);
    with(|s| s.hatch.stop());
    let items = g.get_items();
    for i in 0..items.row_count() {
        set_row(&items, i, |it| {
            it.busy = true;
            it.measured = false;
            it.egg = false;
            it.nibbles = 0;
        });
    }
    let w = app.as_weak();
    std::thread::spawn(move || {
        for (i, id) in ALL.iter().enumerate() {
            let size = cleaner::measure(*id);
            let _ = w.upgrade_in_event_loop(move |app| {
                with(|s| s.sizes[i] = Some(size));
                set_row(&app.global::<Clean>().get_items(), i, |it| {
                    it.busy = false;
                    it.measured = true;
                    it.size = fmt::size(size).into();
                    it.bytes = size as f32;
                });
                update_total(&app);
            });
        }
        let _ = w.upgrade_in_event_loop(|app| app.global::<Clean>().set_state(2));
    });
}

fn clean(app: &AppWindow) {
    let g = app.global::<Clean>();
    let selected: Vec<(usize, Id)> =
        with(|s| ALL.iter().enumerate().filter(|(i, _)| s.checked[*i]).map(|(i, id)| (i, *id)).collect());
    if selected.is_empty() {
        return;
    }
    g.set_state(3);
    g.set_message("".into());
    // Every chosen row becomes an egg; the vulture hops from egg to egg and
    // eats each one in a few bites.
    with(|s| s.hatch.stop());
    let items = g.get_items();
    for i in 0..items.row_count() {
        let chosen = selected.iter().any(|(j, _)| *j == i);
        set_row(&items, i, |it| {
            it.egg = chosen;
            it.nibbles = 0;
        });
    }
    bird::forage(app, bird::CLEAN);
    let count = selected.len() * NIBBLES as usize;
    let w = app.as_weak();
    std::thread::spawn(move || {
        // Old downloads only move to the Recycle Bin: their space is not free yet.
        let (mut freed, mut moved, mut skipped) = (0u64, 0u64, 0u64);
        for (i, id) in selected {
            let started = std::time::Instant::now();
            let _ = w.upgrade_in_event_loop(move |app| {
                let g = app.global::<Clean>();
                g.set_current(i as i32);
                set_row(&g.get_items(), i, |it| it.busy = true);
            });
            let got = cleaner::clean(id);
            let left = cleaner::measure(id);
            if id == Id::OldDownloads {
                moved += got;
            } else {
                freed += got;
            }
            skipped += left;
            bird::pace(started, bird::HOP);
            let _ = w.upgrade_in_event_loop(move |app| {
                with(|s| s.sizes[i] = Some(left));
                set_row(&app.global::<Clean>().get_items(), i, |it| {
                    it.busy = false;
                    it.size = fmt::size(left).into();
                    it.bytes = left as f32;
                });
                update_total(&app);
            });
            // Little by little: crack, open, gone. The size that was freed
            // flies into the beak with the last bite.
            for n in 1..=NIBBLES {
                let _ = w.upgrade_in_event_loop(move |app| {
                    set_row(&app.global::<Clean>().get_items(), i, |it| it.nibbles = n);
                    let morsel = if n == NIBBLES && got > 0 { fmt::size(got) } else { String::new() };
                    bird::bite(&app, count, &morsel);
                });
                bird::pace(std::time::Instant::now(), bird::PECK);
            }
        }
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Clean>();
            g.set_current(-1);
            g.set_state(2);
            let weak = app.as_weak();
            with(|s| {
                s.hatch.start(slint::TimerMode::SingleShot, HATCH_AFTER, move || {
                    let Some(app) = weak.upgrade() else { return };
                    let items = app.global::<Clean>().get_items();
                    for i in 0..items.row_count() {
                        set_row(&items, i, |it| {
                            it.egg = false;
                            it.nibbles = 0;
                        });
                    }
                })
            });
            bird::come_home(&app, bird::CLEAN, (freed + moved > 0).then(|| bird::ate(&fmt::size(freed + moved))));
            g.set_message_kind(if freed + moved > 0 { 1 } else { 2 });
            g.set_message(result_message(freed, moved, skipped).into());
        });
    });
}

fn result_message(freed: u64, moved: u64, skipped: u64) -> String {
    let mut parts = Vec::new();
    if freed > 0 {
        parts.push(format!("{} {}.", tx("Done! You freed", "¡Listo! Has liberado"), fmt::size(freed)));
    }
    if moved > 0 {
        parts.push(format!(
            "{} {}",
            fmt::size(moved),
            tx(
                "of old downloads went to the Recycle Bin: empty it to get that space back.",
                "de descargas antiguas están en la Papelera: vacíala para recuperar ese espacio."
            )
        ));
    }
    if parts.is_empty() {
        parts.push(tx("Nothing could be deleted.", "No se pudo borrar nada.").into());
    }
    if skipped > 0 {
        parts.push(tx("Files in use by open programs were skipped.", "Se omitieron los archivos que usan programas abiertos.").into());
    }
    parts.join(" ")
}

pub fn relocalize(app: &AppWindow) {
    let g = app.global::<Clean>();
    g.set_message("".into());
    // Row by row, so that it also works in the middle of a clean.
    let items = g.get_items();
    for (i, id) in ALL.iter().enumerate() {
        let size = with(|s| s.sizes[i]);
        set_row(&items, i, |it| {
            it.name = id.name().into();
            it.description = id.description().into();
            it.size = size.map(fmt::size).unwrap_or_default().into();
        });
    }
    update_total(app);
}

#[cfg(test)]
mod tests {
    use super::result_message;

    #[test]
    fn result_says_what_happened() {
        // Only what does not depend on the language, which other tests change.
        assert_ne!(result_message(0, 0, 5), result_message(0, 0, 0));
        assert!(result_message(1024, 0, 0).contains("1 KB"));
        assert!(!result_message(0, 2048, 0).starts_with(['D', '¡']));
    }
}
