//! "Clean up" page.

use std::cell::RefCell;

use slint::{ComponentHandle, Model};

use super::{bird, model, set_row};
use crate::cleaner::{self, Id, ALL};
use crate::i18n::tx;
use crate::{fmt, AppWindow, Clean, CleanItem};

#[derive(Default)]
struct State {
    sizes: Vec<Option<u64>>,
    checked: Vec<bool>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        sizes: vec![None; ALL.len()],
        checked: ALL.iter().map(|id| id.default_checked()).collect(),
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
            })
            .collect()
    });
    app.global::<Clean>().set_items(model(items));
    update_total(app);
}

fn update_total(app: &AppWindow) {
    let total: u64 = with(|s| s.sizes.iter().zip(&s.checked).filter(|(_, c)| **c).map(|(s, _)| s.unwrap_or(0)).sum());
    let g = app.global::<Clean>();
    g.set_total(fmt::size(total).into());
    g.set_can_clean(total > 0);
}

pub fn analyze(app: &AppWindow) {
    let g = app.global::<Clean>();
    if g.get_state() == 1 || g.get_state() == 3 {
        return;
    }
    g.set_state(1);
    g.set_message("".into());
    bird::quiet(app, bird::CLEAN);
    let items = g.get_items();
    for i in 0..items.row_count() {
        set_row(&items, i, |it| {
            it.busy = true;
            it.measured = false;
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
    // The vulture hops from row to row and eats each one.
    bird::forage(app, bird::CLEAN);
    let count = selected.len();
    let w = app.as_weak();
    std::thread::spawn(move || {
        let mut freed = 0u64;
        for (i, id) in selected {
            let started = std::time::Instant::now();
            let _ = w.upgrade_in_event_loop(move |app| {
                let g = app.global::<Clean>();
                g.set_current(i as i32);
                set_row(&g.get_items(), i, |it| it.busy = true);
            });
            let got = cleaner::clean(id);
            freed += got;
            let left = cleaner::measure(id);
            bird::pace(started, bird::HOP);
            let _ = w.upgrade_in_event_loop(move |app| {
                with(|s| s.sizes[i] = Some(left));
                set_row(&app.global::<Clean>().get_items(), i, |it| {
                    it.busy = false;
                    it.size = fmt::size(left).into();
                    it.bytes = left as f32;
                });
                update_total(&app);
                let morsel = if got > 0 { fmt::size(got) } else { String::new() };
                bird::bite(&app, count, &morsel);
            });
            bird::pace(std::time::Instant::now(), bird::PECK);
        }
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Clean>();
            g.set_current(-1);
            g.set_state(2);
            bird::come_home(&app, bird::CLEAN, (freed > 0).then(|| bird::ate(&fmt::size(freed))));
            g.set_message_kind(1);
            g.set_message(
                format!(
                    "{} {}. {}",
                    tx("Done! You freed", "¡Listo! Liberaste"),
                    fmt::size(freed),
                    tx("Files in use by open programs were skipped.", "Se omitieron los archivos que usan programas abiertos.")
                )
                .into(),
            );
        });
    });
}

pub fn relocalize(app: &AppWindow) {
    let state = app.global::<Clean>().get_state();
    if state != 1 && state != 3 {
        rebuild(app);
    }
}
