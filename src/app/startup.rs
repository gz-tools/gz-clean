//! "Startup" page.

use std::cell::RefCell;
use std::collections::HashMap;

use slint::ComponentHandle;

use super::{bird, icon_image, initial, model, name_color, set_row};
use crate::i18n::tx;
use crate::startup::{self, Entry, Source};
use crate::sys::{self, IconData};
use crate::{AppWindow, Startup, StartupItem};

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    icons: HashMap<usize, slint::Image>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(app: &AppWindow) {
    let g = app.global::<Startup>();
    let w = app.as_weak();
    g.on_refresh(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Startup>().set_message("".into());
            load(&app);
        }
    });
    let w = app.as_weak();
    g.on_toggle(move |id, enabled| {
        let Some(app) = w.upgrade() else { return };
        let Some(entry) = with(|s| s.entries.get(id as usize).cloned()) else { return };
        let g = app.global::<Startup>();
        match startup::set_enabled(&entry, enabled) {
            Ok(()) => {
                with(|s| s.entries[id as usize].enabled = enabled);
                set_row(&g.get_items(), id as usize, |it| it.enabled = enabled);
                update_summary(&app);
            }
            Err(e) => {
                set_row(&g.get_items(), id as usize, |it| it.enabled = !enabled);
                bird::flutter(&app, bird::STARTUP);
                g.set_message_kind(3);
                g.set_message(format!("{} {e}", tx("Could not change it:", "No se pudo cambiar:")).into());
            }
        }
    });
    g.on_reveal(move |id| {
        if let Some(e) = with(|s| s.entries.get(id as usize).cloned()) {
            if let Some(exe) = e.exe {
                sys::reveal(&exe);
            }
        }
    });
    let w = app.as_weak();
    g.on_dismiss_message(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Startup>().set_message("".into());
        }
    });
}

fn source_label(s: Source) -> &'static str {
    match s {
        Source::UserRun => tx("This user", "Este usuario"),
        Source::MachineRun | Source::MachineRun32 => tx("All users", "Todos los usuarios"),
        Source::UserFolder => tx("Startup folder", "Carpeta Inicio"),
        Source::CommonFolder => tx("Startup folder (all)", "Carpeta Inicio (todos)"),
    }
}

pub fn load(app: &AppWindow) {
    let g = app.global::<Startup>();
    g.set_loading(true);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let entries = startup::list();
        let icons: Vec<(usize, IconData)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let exe = e.exe.as_ref()?;
                sys::extract_icon(exe, 0).map(|d| (i, d))
            })
            .collect();
        let _ = w.upgrade_in_event_loop(move |app| {
            with(|s| {
                s.entries = entries;
                s.icons = icons.iter().map(|(i, d)| (*i, icon_image(d))).collect();
            });
            rebuild(&app);
            app.global::<Startup>().set_loading(false);
        });
    });
}

fn rebuild(app: &AppWindow) {
    let items: Vec<StartupItem> = with(|s| {
        s.entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let icon = s.icons.get(&i).cloned();
                StartupItem {
                    id: i as i32,
                    name: e.name.clone().into(),
                    command: e.command.clone().into(),
                    source: source_label(e.source).into(),
                    enabled: e.enabled,
                    can_reveal: e.exe.is_some(),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                    initial: initial(&e.name),
                    color: name_color(&e.name),
                }
            })
            .collect()
    });
    app.global::<Startup>().set_items(model(items));
    update_summary(app);
}

fn update_summary(app: &AppWindow) {
    let (on, total) = with(|s| (s.entries.iter().filter(|e| e.enabled).count(), s.entries.len()));
    let text = if total == 0 {
        String::new()
    } else {
        format!("{on} {} {total} {}", tx("of", "de"), tx("start with Windows", "se abren al iniciar Windows"))
    };
    app.global::<Startup>().set_summary(text.into());
}

pub fn relocalize(app: &AppWindow) {
    app.global::<Startup>().set_message("".into());
    rebuild(app);
}
