//! "Duplicates" page.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use slint::ComponentHandle;

use super::{bird, model, set_row};
use crate::dupes::{self, Group, Progress};
use crate::i18n::tx;
use crate::{fmt, sys, AppWindow, DupeRow, Dupes};

const MIN_SIZES: [u64; 4] = [100 * 1024, 1024 * 1024, 10 * 1024 * 1024, 100 * 1024 * 1024];

#[derive(Default)]
struct State {
    folder: PathBuf,
    groups: Vec<Group>,
    checked: Vec<Vec<bool>>,
    /// Row index -> (group, file); `None` file for header rows.
    rows: Vec<(usize, Option<usize>)>,
    progress: Option<Arc<Progress>>,
    timer: Option<slint::Timer>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(app: &AppWindow) {
    let folder = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
    app.global::<Dupes>().set_folder(folder.display().to_string().into());
    with(|s| s.folder = folder);

    let g = app.global::<Dupes>();
    let w = app.as_weak();
    g.on_choose_folder(move || {
        let Some(app) = w.upgrade() else { return };
        if let Some(dir) = sys::pick_folder(tx("Choose where to look for duplicates", "Elige dónde buscar duplicados")) {
            let g = app.global::<Dupes>();
            g.set_folder(dir.display().to_string().into());
            let changed = with(|s| std::mem::replace(&mut s.folder, dir.clone()) != dir);
            // The results on screen were of the other folder.
            if changed && g.get_state() == 2 {
                with(|s| {
                    s.groups.clear();
                    s.checked.clear();
                });
                rebuild(&app);
                g.set_message("".into());
                g.set_state(0);
            }
        }
    });
    let w = app.as_weak();
    g.on_scan(move || {
        if let Some(app) = w.upgrade() {
            scan(&app);
        }
    });
    let w = app.as_weak();
    g.on_cancel(move || {
        with(|s| {
            if let Some(p) = &s.progress {
                p.cancel.store(true, Ordering::Relaxed);
            }
            s.timer = None;
        });
        if let Some(app) = w.upgrade() {
            app.global::<Dupes>().set_state(0);
        }
    });
    let w = app.as_weak();
    g.on_toggle(move |row| {
        let Some(app) = w.upgrade() else { return };
        toggle(&app, row as usize);
    });
    let w = app.as_weak();
    g.on_auto_select(move |mode| {
        let Some(app) = w.upgrade() else { return };
        with(|s| {
            for (g, checks) in s.groups.iter().zip(s.checked.iter_mut()) {
                // Files are sorted oldest first.
                let keep = if mode == 1 { g.files.len() - 1 } else { 0 };
                for (i, c) in checks.iter_mut().enumerate() {
                    *c = mode != 2 && i != keep;
                }
            }
        });
        rebuild(&app);
    });
    g.on_reveal(move |row| {
        let path = with(|s| {
            let (g, f) = *s.rows.get(row as usize)?;
            Some(s.groups[g].files[f?].path.clone())
        });
        if let Some(p) = path {
            sys::reveal(&p);
        }
    });
    let w = app.as_weak();
    g.on_delete_selected(move || {
        if let Some(app) = w.upgrade() {
            delete_selected(&app);
        }
    });
    let w = app.as_weak();
    g.on_dismiss_message(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Dupes>().set_message("".into());
        }
    });
}

fn scan(app: &AppWindow) {
    let g = app.global::<Dupes>();
    let min = MIN_SIZES[g.get_min_size_index().clamp(0, 3) as usize];
    let folder = with(|s| s.folder.clone());
    let progress = Arc::new(Progress::default());
    g.set_state(1);
    g.set_message("".into());
    bird::quiet(app, bird::DUPES);
    g.set_indeterminate(true);
    g.set_progress(0.0);
    g.set_progress_text(tx("Listing files…", "Buscando archivos…").into());

    let timer = slint::Timer::default();
    let w = app.as_weak();
    let p = progress.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(150), move || {
        let Some(app) = w.upgrade() else { return };
        let g = app.global::<Dupes>();
        if p.phase.load(Ordering::Relaxed) == 0 {
            g.set_indeterminate(true);
            g.set_progress_text(
                fmt::counted(
                    p.found.load(Ordering::Relaxed),
                    tx("file found…", "archivo encontrado…"),
                    tx("files found…", "archivos encontrados…"),
                )
                .into(),
            );
        } else {
            let (done, total) = (p.done.load(Ordering::Relaxed), p.total.load(Ordering::Relaxed).max(1));
            g.set_indeterminate(false);
            g.set_progress(done as f32 / total as f32);
            g.set_progress_text(tx("Comparing files with the same size…", "Comparando archivos del mismo tamaño…").into());
        }
    });
    with(|s| {
        s.progress = Some(progress.clone());
        s.timer = Some(timer);
    });

    let w = app.as_weak();
    std::thread::spawn(move || {
        let result = dupes::find(&folder, min, &progress);
        let _ = w.upgrade_in_event_loop(move |app| {
            let current = with(|s| s.progress.as_ref().is_some_and(|p| Arc::ptr_eq(p, &progress)));
            if !current {
                return;
            }
            with(|s| s.timer = None);
            let Some(groups) = result else { return };
            with(|s| {
                s.checked = groups.iter().map(|g| (0..g.files.len()).map(|i| i != 0).collect()).collect();
                s.groups = groups;
            });
            rebuild(&app);
            app.global::<Dupes>().set_state(2);
        });
    });
}

fn rebuild(app: &AppWindow) {
    let (rows, map, summary, selected, sel_bytes, wasted) = with(|s| {
        let mut rows = Vec::new();
        let mut map = Vec::new();
        for (gi, g) in s.groups.iter().enumerate() {
            rows.push(DupeRow {
                header: true,
                group: gi as i32,
                file: -1,
                title: format!("{} {} · {}", g.files.len(), tx("copies", "copias"), fmt::size(g.size)).into(),
                detail: format!("{} {}", fmt::size(g.wasted()), tx("can be freed", "se pueden liberar")).into(),
                size: fmt::size(g.size).into(),
                checked: false,
            });
            map.push((gi, None));
            for (fi, f) in g.files.iter().enumerate() {
                let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let dir = f.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                rows.push(DupeRow {
                    header: false,
                    group: gi as i32,
                    file: fi as i32,
                    title: name.into(),
                    detail: format!("{dir}  ·  {} {}", tx("modified", "modificado"), fmt::show_date(&fmt::date(f.modified))).into(),
                    size: fmt::size(f.size).into(),
                    checked: s.checked[gi][fi],
                });
                map.push((gi, Some(fi)));
            }
        }
        let wasted: u64 = s.groups.iter().map(|g| g.wasted()).sum();
        let summary = format!(
            "{} · {} {}",
            fmt::counted(
                s.groups.len() as u64,
                tx("group of duplicates", "grupo de duplicados"),
                tx("groups of duplicates", "grupos de duplicados")
            ),
            fmt::size(wasted),
            tx("can be freed", "se pueden liberar")
        );
        let mut selected = 0u64;
        let mut bytes = 0u64;
        for (g, checks) in s.groups.iter().zip(&s.checked) {
            for c in checks {
                if *c {
                    selected += 1;
                    bytes += g.size;
                }
            }
        }
        (rows, map, summary, selected, bytes, wasted)
    });
    with(|s| s.rows = map);
    let g = app.global::<Dupes>();
    g.set_rows(model(rows));
    g.set_summary(summary.into());
    g.set_wasted(fmt::size(wasted).into());
    set_selection_summary(app, selected, sel_bytes);
}

fn set_selection_summary(app: &AppWindow, count: u64, bytes: u64) {
    let g = app.global::<Dupes>();
    g.set_selected_count(count as i32);
    g.set_selected_summary(
        format!(
            "{} · {}",
            fmt::counted(
                count,
                tx("file selected", "archivo seleccionado"),
                tx("files selected", "archivos seleccionados")
            ),
            fmt::size(bytes)
        )
        .into(),
    );
}

fn toggle(app: &AppWindow, row: usize) {
    let result = with(|s| {
        let (g, f) = *s.rows.get(row)?;
        let f = f?;
        let new = !s.checked[g][f];
        // Never allow every copy of a file to be selected.
        if new && s.checked[g].iter().enumerate().all(|(i, c)| i == f || *c) {
            return Some(Err(()));
        }
        s.checked[g][f] = new;
        let mut count = 0;
        let mut bytes = 0;
        for (grp, checks) in s.groups.iter().zip(&s.checked) {
            for c in checks {
                if *c {
                    count += 1;
                    bytes += grp.size;
                }
            }
        }
        Some(Ok((new, count, bytes)))
    });
    let g = app.global::<Dupes>();
    match result {
        Some(Ok((new, count, bytes))) => {
            set_row(&g.get_rows(), row, |r| r.checked = new);
            set_selection_summary(app, count, bytes);
        }
        Some(Err(())) => {
            g.set_message_kind(2);
            g.set_message(tx("Keep at least one copy of every file.", "Conserva al menos una copia de cada archivo.").into());
            bird::flutter(app, bird::DUPES);
        }
        None => {}
    }
}

fn delete_selected(app: &AppWindow) {
    let paths: Vec<PathBuf> = with(|s| {
        s.groups
            .iter()
            .zip(&s.checked)
            .flat_map(|(g, c)| g.files.iter().zip(c).filter(|(_, c)| **c).map(|(f, _)| f.path.clone()))
            .collect()
    });
    if paths.is_empty() {
        return;
    }
    let g = app.global::<Dupes>();
    g.set_state(3);
    g.set_message("".into());
    bird::chew(app);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let result = sys::recycle(&paths);
        let gone: Vec<PathBuf> = paths.into_iter().filter(|p| !p.exists()).collect();
        let _ = w.upgrade_in_event_loop(move |app| {
            let freed = with(|s| {
                let mut freed = 0;
                let mut groups = Vec::new();
                let mut checked = Vec::new();
                for (mut g, c) in std::mem::take(&mut s.groups).into_iter().zip(std::mem::take(&mut s.checked)) {
                    let mut keep_checks = Vec::new();
                    let mut files = Vec::new();
                    for (f, c) in g.files.into_iter().zip(c) {
                        if gone.contains(&f.path) {
                            freed += f.size;
                        } else {
                            files.push(f);
                            keep_checks.push(c);
                        }
                    }
                    if files.len() > 1 {
                        g.files = files;
                        groups.push(g);
                        checked.push(keep_checks);
                    }
                }
                s.groups = groups;
                s.checked = checked;
                freed
            });
            rebuild(&app);
            let g = app.global::<Dupes>();
            g.set_state(2);
            bird::swallow(&app, bird::DUPES, result.is_ok().then(|| bird::ate(&fmt::size(freed))), true);
            match result {
                Ok(()) => {
                    g.set_message_kind(1);
                    g.set_message(
                        format!("{} {}", tx("Moved to the Recycle Bin:", "Movido a la Papelera:"), fmt::size(freed)).into(),
                    );
                }
                Err(e) => {
                    g.set_message_kind(3);
                    g.set_message(format!("{} {e}", tx("Some files could not be moved:", "Algunos archivos no se pudieron mover:")).into());
                }
            }
        });
    });
}

pub fn relocalize(app: &AppWindow) {
    app.global::<Dupes>().set_message("".into());
    if app.global::<Dupes>().get_state() == 2 {
        rebuild(app);
    }
}
