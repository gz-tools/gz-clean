//! "Programs" page: list, search, batch uninstall and leftovers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc;

use slint::ComponentHandle;

use super::{bird, icon_image, initial, model, name_color, set_row};
use crate::i18n::tx;
use crate::programs::leftovers::{self, Confidence, Leftover};
use crate::programs::uninstall::{self, Outcome};
use crate::programs::{self, Kind, Program};
use crate::sys::{self, IconData, RestorePoint};
use crate::{fmt, AppWindow, LeftoverItem, ProgramItem, Programs, Settings};

#[derive(Default)]
struct State {
    all: Vec<Program>,
    /// Whether its folder can be shown in Explorer.
    located: Vec<bool>,
    /// Whether its uninstaller is gone.
    broken: Vec<bool>,
    icons: HashMap<usize, slint::Image>,
    checked: HashSet<String>,
    /// Indices into `all` currently shown, in display order.
    visible: Vec<usize>,
    /// Indices into `all` being uninstalled.
    queue: Vec<usize>,
    leftovers: Vec<Leftover>,
    left_checked: Vec<bool>,
    restore_answer: Option<mpsc::Sender<bool>>,
    /// Desktop programs whose uninstaller failed or was cancelled: they can be
    /// removed by force (leftovers + their entry in the list).
    stuck: Vec<Program>,
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(app: &AppWindow) {
    let g = app.global::<Programs>();
    g.set_state(0);

    let w = app.as_weak();
    g.on_refresh(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Programs>().set_message("".into());
            load(&app);
        }
    });
    let w = app.as_weak();
    g.on_search_changed(move |_| {
        if let Some(app) = w.upgrade() {
            rebuild(&app);
        }
    });
    let w = app.as_weak();
    g.on_sort_changed(move |_| {
        if let Some(app) = w.upgrade() {
            rebuild(&app);
        }
    });
    let w = app.as_weak();
    g.on_filter_changed(move |_| {
        if let Some(app) = w.upgrade() {
            rebuild(&app);
        }
    });
    let w = app.as_weak();
    g.on_toggle(move |id| {
        let Some(app) = w.upgrade() else { return };
        let now = with(|s| {
            let key = s.all.get(id as usize)?.key();
            let on = !s.checked.remove(&key);
            if on {
                s.checked.insert(key);
            }
            let row = s.visible.iter().position(|&v| v == id as usize)?;
            Some((row, on))
        });
        if let Some((row, on)) = now {
            set_row(&app.global::<Programs>().get_items(), row, |it| it.checked = on);
        }
        update_selection(&app);
    });
    g.on_reveal(|id| {
        if let Some(dir) = with(|s| s.all.get(id as usize).and_then(|p| p.install_location.clone())) {
            sys::reveal(&dir);
        }
    });
    let w = app.as_weak();
    g.on_clear_selection(move || {
        let Some(app) = w.upgrade() else { return };
        with(|s| s.checked.clear());
        rebuild(&app);
    });
    let w = app.as_weak();
    g.on_uninstall(move || {
        if let Some(app) = w.upgrade() {
            let keys = with(|s| s.checked.clone());
            start_uninstall(&app, &keys);
        }
    });
    let w = app.as_weak();
    g.on_uninstall_one(move |id| {
        let Some(app) = w.upgrade() else { return };
        if let Some(p) = program(id) {
            start_uninstall(&app, &HashSet::from([p.key()]));
        }
    });
    let w = app.as_weak();
    g.on_force_one(move |id| {
        let Some(app) = w.upgrade() else { return };
        if let Some(p) = program(id) {
            with(|s| {
                s.leftovers.clear();
                s.left_checked.clear();
                s.stuck = vec![p];
            });
            force(&app);
        }
    });
    let w = app.as_weak();
    g.on_modify(move |id| {
        let Some(app) = w.upgrade() else { return };
        let Some(p) = program(id) else { return };
        if let Err(e) = uninstall::modify(&p) {
            let g = app.global::<Programs>();
            g.set_message_kind(2);
            g.set_message(format!("{} {}: {e}", tx("Could not open the installer of", "No se pudo abrir el instalador de"), p.name).into());
        }
    });
    g.on_search_online(|id| {
        if let Some(p) = program(id) {
            sys::open_url(&search_url(&p));
        }
    });
    let w = app.as_weak();
    g.on_continue_without_restore(move |go| {
        if let Some(app) = w.upgrade() {
            app.global::<Programs>().set_ask_no_restore(false);
        }
        if let Some(tx) = with(|s| s.restore_answer.take()) {
            let _ = tx.send(go);
        }
    });
    let w = app.as_weak();
    g.on_force(move || {
        if let Some(app) = w.upgrade() {
            force(&app);
        }
    });
    let w = app.as_weak();
    g.on_toggle_leftover(move |id| {
        let Some(app) = w.upgrade() else { return };
        let now = with(|s| {
            let c = s.left_checked.get_mut(id as usize)?;
            *c = !*c;
            Some(*c)
        });
        if let Some(c) = now {
            set_row(&app.global::<Programs>().get_leftovers(), id as usize, |it| it.checked = c);
            update_leftover_count(&app);
        }
    });
    let w = app.as_weak();
    g.on_select_leftovers(move |mode| {
        let Some(app) = w.upgrade() else { return };
        with(|s| {
            for (l, c) in s.leftovers.iter().zip(s.left_checked.iter_mut()) {
                *c = match mode {
                    0 => l.confidence == Confidence::High,
                    1 => true,
                    _ => false,
                };
            }
        });
        rebuild_leftovers(&app);
    });
    let w = app.as_weak();
    g.on_delete_leftovers(move || {
        if let Some(app) = w.upgrade() {
            delete_leftovers(&app);
        }
    });
    let w = app.as_weak();
    g.on_skip_leftovers(move || {
        if let Some(app) = w.upgrade() {
            back_to_list(&app);
        }
    });
    let w = app.as_weak();
    g.on_finish(move || {
        if let Some(app) = w.upgrade() {
            back_to_list(&app);
        }
    });
    let w = app.as_weak();
    g.on_dismiss_message(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Programs>().set_message("".into());
        }
    });
}

fn program(id: i32) -> Option<Program> {
    with(|s| s.all.get(id as usize).cloned())
}

/// A web search for the program, for when its name says nothing.
fn search_url(p: &Program) -> String {
    let mut url = String::from("https://duckduckgo.com/?q=");
    for b in format!("{} {}", p.name, p.publisher).trim().bytes() {
        if b.is_ascii_alphanumeric() {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Loads the program list in the background, then icons and missing sizes.
pub fn load(app: &AppWindow) {
    let g = app.global::<Programs>();
    g.set_state(0);
    let generation = with(|s| {
        s.generation += 1;
        s.generation
    });
    let w = app.as_weak();
    std::thread::spawn(move || {
        let all = programs::list();
        // Store apps live in a folder Windows does not let people open.
        let located: Vec<bool> = all
            .iter()
            .map(|p| p.kind == Kind::Desktop && p.install_location.as_ref().is_some_and(|d| d.is_dir()))
            .collect();
        let broken: Vec<bool> = all.iter().map(uninstall::is_broken).collect();
        let list = all.clone();
        let _ = w.upgrade_in_event_loop(move |app| {
            if with(|s| s.generation) != generation {
                return;
            }
            with(|s| {
                s.all = all;
                s.located = located;
                s.broken = broken;
                s.icons.clear();
                let keys: HashSet<String> = s.all.iter().map(Program::key).collect();
                s.checked.retain(|k| keys.contains(k));
            });
            rebuild(&app);
            app.global::<Programs>().set_state(1);
        });

        // Icons, a few at a time so they pop in progressively.
        let mut batch: Vec<(usize, IconData)> = Vec::new();
        for (i, p) in list.iter().enumerate() {
            if let Some(d) = load_icon(p) {
                batch.push((i, d));
            }
            if batch.len() >= 24 || i + 1 == list.len() {
                let send = std::mem::take(&mut batch);
                let _ = w.upgrade_in_event_loop(move |app| {
                    if with(|s| s.generation) != generation {
                        return;
                    }
                    with(|s| {
                        for (i, d) in &send {
                            s.icons.insert(*i, icon_image(d));
                        }
                    });
                    refresh_icons(&app);
                });
            }
        }

        // Sizes that the registry does not provide.
        let mut sizes = Vec::new();
        for (i, p) in list.iter().enumerate() {
            if p.size == 0 {
                if let Some(dir) = p.install_location.as_ref().filter(|d| d.is_dir()) {
                    let size = programs::folder_size(dir);
                    if size > 0 {
                        sizes.push((i, size));
                    }
                }
            }
        }
        if !sizes.is_empty() {
            let _ = w.upgrade_in_event_loop(move |app| {
                if with(|s| s.generation) != generation {
                    return;
                }
                with(|s| {
                    for (i, size) in sizes {
                        if let Some(p) = s.all.get_mut(i) {
                            p.size = size;
                        }
                    }
                });
                rebuild(&app);
            });
        }
    });
}

fn load_icon(p: &Program) -> Option<IconData> {
    if let Some((path, index)) = &p.icon {
        if let Some(d) = sys::extract_icon(path, *index) {
            return Some(d);
        }
    }
    let logo = p.logo.as_ref()?;
    // Store logos are PNG files: let Slint decode them on the UI thread.
    let bytes = std::fs::read(logo).ok()?;
    let img = image_from_png(&bytes)?;
    Some(img)
}

/// Decodes a Store logo (PNG) off the UI thread.
fn image_from_png(bytes: &[u8]) -> Option<IconData> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
    let img = if img.width() > 64 {
        image::imageops::resize(&img, 64, 64 * img.height() / img.width().max(1), image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Some(IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

fn program_item(s: &State, i: usize) -> ProgramItem {
    let p = &s.all[i];
    let icon = s.icons.get(&i).cloned();
    ProgramItem {
        id: i as i32,
        name: p.name.clone().into(),
        publisher: p.publisher.clone().into(),
        version: p.version.clone().into(),
        size: if p.size > 0 { fmt::size(p.size) } else { String::new() }.into(),
        date: fmt::show_date(&p.install_date).into(),
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        initial: initial(&p.name),
        color: name_color(&p.name),
        checked: s.checked.contains(&p.key()),
        store: p.kind == Kind::Store,
        can_reveal: s.located.get(i).copied().unwrap_or(false),
        can_modify: p.modify_command.is_some(),
        broken: s.broken.get(i).copied().unwrap_or(false),
        status: 0,
        status_text: "".into(),
    }
}

/// Applies search, filter and sort, and rebuilds the list model.
fn rebuild(app: &AppWindow) {
    let g = app.global::<Programs>();
    let query = fold(&g.get_search());
    let filter = g.get_filter();
    let sort = g.get_sort();
    let (items, count, shown) = with(|s| {
        let mut visible: Vec<usize> = (0..s.all.len())
            .filter(|&i| {
                let p = &s.all[i];
                let kind_ok = match filter {
                    1 => p.kind == Kind::Desktop,
                    2 => p.kind == Kind::Store,
                    3 => s.broken.get(i).copied().unwrap_or(false),
                    _ => true,
                };
                kind_ok && matches(&query, &p.name, &p.publisher)
            })
            .collect();
        match sort {
            1 => visible.sort_by(|&a, &b| s.all[b].size.cmp(&s.all[a].size)),
            2 => visible.sort_by(|&a, &b| s.all[b].install_date.cmp(&s.all[a].install_date)),
            _ => visible.sort_by_key(|&i| s.all[i].name.to_lowercase()),
        }
        // What is being searched for comes before what only mentions it.
        if !query.trim().is_empty() {
            visible.sort_by_key(|&i| rank(&query, &s.all[i].name));
        }
        let items: Vec<ProgramItem> = visible.iter().map(|&i| program_item(s, i)).collect();
        let shown = visible.len();
        s.visible = visible;
        (items, s.all.len(), shown)
    });
    g.set_items(model(items));
    let label = if shown == count {
        fmt::counted(
            count as u64,
            tx("program installed", "programa instalado"),
            tx("programs installed", "programas instalados"),
        )
    } else {
        format!("{} {} {}", fmt::count(shown as u64), tx("of", "de"), fmt::count(count as u64))
    };
    g.set_count_label(label.into());
    update_selection(app);
}

/// Lowercase and without accents, so that "musica" finds "Música".
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Every word of the (folded) query is in the name or the publisher.
fn matches(query: &str, name: &str, publisher: &str) -> bool {
    let text = format!("{} {}", fold(name), fold(publisher));
    query.split_whitespace().all(|w| text.contains(w))
}

/// 0 = that is its name, 1 = starts with it, 2 = one of its words does, 3 = the rest.
fn rank(query: &str, name: &str) -> u8 {
    let (query, name) = (query.trim(), fold(name));
    if name == query {
        0
    } else if name.starts_with(query) {
        1
    } else if name.split_whitespace().any(|w| w.starts_with(query)) {
        2
    } else {
        3
    }
}

fn refresh_icons(app: &AppWindow) {
    let items = app.global::<Programs>().get_items();
    let updates: Vec<(usize, slint::Image)> = with(|s| {
        s.visible.iter().enumerate().filter_map(|(row, i)| s.icons.get(i).map(|img| (row, img.clone()))).collect()
    });
    for (row, img) in updates {
        set_row(&items, row, |it| {
            if !it.has_icon {
                it.icon = img;
                it.has_icon = true;
            }
        });
    }
}

fn update_selection(app: &AppWindow) {
    let (count, bytes) = with(|s| {
        let sel: Vec<&Program> = s.all.iter().filter(|p| s.checked.contains(&p.key())).collect();
        (sel.len(), sel.iter().map(|p| p.size).sum::<u64>())
    });
    let g = app.global::<Programs>();
    g.set_selected_count(count as i32);
    g.set_selected_size(fmt::size(bytes).into());
}

fn queue_model(s: &State) -> Vec<ProgramItem> {
    s.queue
        .iter()
        .map(|&i| {
            let mut it = program_item(s, i);
            it.status_text = tx("Waiting", "En espera").into();
            it
        })
        .collect()
}

fn start_uninstall(app: &AppWindow, keys: &HashSet<String>) {
    let settings = app.global::<Settings>();
    let quiet = settings.get_quiet_uninstall();
    let restore = settings.get_restore_point() && cfg!(windows);
    let clean_after = app.global::<Programs>().get_clean_after();
    let (queue, items) = with(|s| {
        s.queue = s.visible.iter().copied().filter(|&i| keys.contains(&s.all[i].key())).collect();
        // Include selected programs hidden by the current search.
        for i in 0..s.all.len() {
            if keys.contains(&s.all[i].key()) && !s.queue.contains(&i) {
                s.queue.push(i);
            }
        }
        (s.queue.iter().map(|&i| s.all[i].clone()).collect::<Vec<_>>(), queue_model(s))
    });
    if queue.is_empty() {
        return;
    }
    let n = queue.len();
    let g = app.global::<Programs>();
    g.set_queue(model(items));
    g.set_state(2);
    g.set_working(true);
    g.set_progress(0.0);
    g.set_message("".into());
    g.set_progress_title(
        if n == 1 {
            tx("Uninstalling 1 program", "Desinstalando 1 programa").to_string()
        } else {
            format!("{} {n} {}", tx("Uninstalling", "Desinstalando"), tx("programs", "programas"))
        }
        .into(),
    );
    g.set_progress_detail("".into());
    bird::forage(app, bird::PROGRAMS);

    let (answer_tx, answer_rx) = mpsc::channel();
    with(|s| s.restore_answer = Some(answer_tx));

    let w = app.as_weak();
    std::thread::spawn(move || {
        let ui = |f: Box<dyn FnOnce(&AppWindow) + Send>| {
            let _ = w.upgrade_in_event_loop(move |app| f(&app));
        };

        if restore {
            ui(Box::new(|app| {
                app.global::<Programs>().set_restoring(true);
                app.global::<Programs>().set_progress_detail(
                    tx("Creating a restore point… (this can take a minute)", "Creando un punto de restauración… (puede tardar un minuto)").into(),
                )
            }));
            let made = sys::create_restore_point("GZ Clean");
            ui(Box::new(|app| app.global::<Programs>().set_restoring(false)));
            if let RestorePoint::Failed(reason) = made {
                ui(Box::new(move |app| {
                    let g = app.global::<Programs>();
                    g.set_no_restore_reason(reason.into());
                    g.set_ask_no_restore(true);
                }));
                if !answer_rx.recv().unwrap_or(false) {
                    ui(Box::new(|app| {
                        bird::come_home(app, bird::PROGRAMS, None);
                        back_to_list(app);
                    }));
                    return;
                }
            }
        }

        let mut removed: Vec<Program> = Vec::new();
        let mut forced: Vec<Program> = Vec::new();
        let mut stuck: Vec<Program> = Vec::new();
        let (mut ok, mut failed) = (0, 0);
        for (row, p) in queue.iter().enumerate() {
            let name = p.name.clone();
            let started = std::time::Instant::now();
            ui(Box::new(move |app| {
                let g = app.global::<Programs>();
                g.set_progress_detail(name.into());
                set_row(&g.get_queue(), row, |it| {
                    it.status = 1;
                    it.status_text = tx("Uninstalling…", "Desinstalando…").into();
                });
            }));
            let outcome = uninstall::run(p, quiet);
            let (status, text): (i32, String) = match &outcome {
                Outcome::Removed => (2, tx("Uninstalled", "Desinstalado").into()),
                Outcome::StillInstalled => (
                    3,
                    tx(
                        "Still installed (cancelled, or it needs a restart)",
                        "Sigue instalado (se canceló o necesita reiniciar)",
                    )
                    .into(),
                ),
                Outcome::Failed(e) => (4, format!("{} {e}", tx("Error:", "Error:"))),
                Outcome::NoUninstaller => (
                    3,
                    tx("No uninstaller: looking for what is left of it", "Sin desinstalador: se busca lo que queda de él").into(),
                ),
            };
            match outcome {
                Outcome::Removed => {
                    ok += 1;
                    removed.push(p.clone());
                }
                Outcome::NoUninstaller => forced.push(p.clone()),
                _ => {
                    failed += 1;
                    if p.kind == Kind::Desktop {
                        stuck.push(p.clone());
                    }
                }
            }
            let progress = (row + 1) as f32 / n as f32;
            bird::pace(started, bird::HOP);
            let morsel = if p.size > 0 { fmt::size(p.size) } else { String::new() };
            ui(Box::new(move |app| {
                let g = app.global::<Programs>();
                g.set_progress(progress);
                set_row(&g.get_queue(), row, |it| {
                    it.status = status;
                    it.status_text = text.into();
                });
                match status {
                    2 => bird::bite(app, n, &morsel),
                    4 => bird::flutter(app, bird::PROGRAMS),
                    _ => {}
                }
            }));
            bird::pace(std::time::Instant::now(), bird::PECK);
        }

        // Leftovers of what was actually removed, if they were asked for, and
        // everything of the ones with no uninstaller.
        let searched = clean_after && !removed.is_empty();
        let cleanable = if clean_after { removed } else { Vec::new() };
        let mut found: Vec<Leftover> = Vec::new();
        if !cleanable.is_empty() || !forced.is_empty() {
            ui(Box::new(looking_for_leftovers));
            for p in &cleanable {
                found.extend(leftovers::find(p));
            }
            for p in &forced {
                found.extend(leftovers::forced(p));
            }
        }
        let stuck_count = stuck.len() as i32;
        with_later(move |s| s.stuck = stuck);

        ui(Box::new(move |app| {
            let g = app.global::<Programs>();
            g.set_working(false);
            g.set_stuck_count(stuck_count);
            let summary = format!(
                "{}{}",
                fmt::counted(ok as u64, tx("uninstalled", "desinstalado"), tx("uninstalled", "desinstalados")),
                if failed > 0 { format!(", {failed} {}", tx("with problems", "con problemas")) } else { String::new() }
            );
            let done = (ok > 0).then(|| fewer_programs(ok));
            if found.is_empty() {
                bird::come_home(app, bird::PROGRAMS, if failed > 0 { None } else { done });
                g.set_state(2);
                g.set_progress_title(tx("Finished", "Terminado").into());
                g.set_progress_detail(
                    if searched {
                        format!("{summary}. {}", tx("No leftovers found.", "No se encontraron restos."))
                    } else {
                        summary
                    }
                    .into(),
                );
            } else {
                with(|s| {
                    s.left_checked = found.iter().map(|l| l.confidence == Confidence::High).collect();
                    s.leftovers = found;
                });
                rebuild_leftovers(app);
                g.set_state(3);
                bird::come_home(app, bird::PROGRAMS, None);
            }
        }));
    });
}

fn looking_for_leftovers(app: &AppWindow) {
    let g = app.global::<Programs>();
    g.set_state(4);
    g.set_progress_title(tx("Looking for leftovers…", "Buscando restos…").into());
    g.set_progress_detail(
        tx("Checking Program Files, AppData, shortcuts and the registry.", "Revisando Archivos de programa, AppData, accesos directos y el registro.").into(),
    );
}

/// The state lives on the UI thread; workers hand it changes through here.
fn with_later(f: impl FnOnce(&mut State) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

/// Forced uninstall of the programs whose uninstaller failed: look for
/// everything they left, including their entry in Windows' list, and show it
/// on the leftovers screen (folders go to the Recycle Bin, keys are backed up).
fn force(app: &AppWindow) {
    let stuck = with(|s| std::mem::take(&mut s.stuck));
    if stuck.is_empty() {
        return;
    }
    let g = app.global::<Programs>();
    // From the finish screen, or from the leftovers screen of the others.
    let had_leftovers = g.get_state() == 3;
    g.set_stuck_count(0);
    g.set_working(true);
    looking_for_leftovers(app);
    bird::quiet(app, bird::PROGRAMS);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let found: Vec<Leftover> = stuck.iter().flat_map(leftovers::forced).collect();
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Programs>();
            g.set_working(false);
            if found.is_empty() && !had_leftovers {
                g.set_state(2);
                g.set_progress_title(tx("Finished", "Terminado").into());
                g.set_progress_detail(tx("Nothing of them was left.", "No quedaba nada de ellos.").into());
                return;
            }
            with(|s| {
                s.left_checked.extend(found.iter().map(|l| l.confidence == Confidence::High));
                s.leftovers.extend(found);
            });
            rebuild_leftovers(&app);
            g.set_state(3);
        });
    });
}

/// Size of several leftovers, without counting a folder twice when its parent
/// folder is also there.
fn total_size(items: &[Leftover]) -> u64 {
    items
        .iter()
        .filter(|l| {
            let leftovers::Target::Path(p) = &l.target else { return true };
            !items.iter().any(|o| matches!(&o.target, leftovers::Target::Path(op) if op != p && p.starts_with(op)))
        })
        .map(|l| l.size)
        .sum()
}

fn rebuild_leftovers(app: &AppWindow) {
    let (items, total) = with(|s| {
        let items: Vec<LeftoverItem> = s
            .leftovers
            .iter()
            .zip(&s.left_checked)
            .enumerate()
            .map(|(i, (l, c))| LeftoverItem {
                id: i as i32,
                path: l.display().into(),
                kind: if l.is_registry() {
                    2
                } else if l.is_dir() {
                    0
                } else {
                    1
                },
                confidence: l.confidence as i32,
                size: if l.size > 0 { fmt::size(l.size) } else { String::new() }.into(),
                program: l.program.clone().into(),
                checked: *c,
            })
            .collect();
        (items, total_size(&s.leftovers))
    });
    let g = app.global::<Programs>();
    let n = items.len();
    g.set_leftovers(model(items));
    g.set_leftovers_size(fmt::size(total).into());
    g.set_leftovers_summary(
        format!(
            "{} · {}. {}",
            fmt::counted(n as u64, tx("item", "elemento"), tx("items", "elementos")),
            fmt::size(total),
            tx("The safe ones are already selected.", "Los seguros ya están seleccionados.")
        )
        .into(),
    );
    update_leftover_count(app);
}

fn update_leftover_count(app: &AppWindow) {
    let n = with(|s| s.left_checked.iter().filter(|c| **c).count());
    app.global::<Programs>().set_leftovers_selected(n as i32);
}

fn delete_leftovers(app: &AppWindow) {
    let items: Vec<Leftover> =
        with(|s| s.leftovers.iter().zip(&s.left_checked).filter(|(_, c)| **c).map(|(l, _)| l.clone()).collect());
    let size = total_size(&items);
    let g = app.global::<Programs>();
    g.set_working(true);
    bird::chew(app);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = crate::settings::data_dir().join("registry-backups").join(stamp.to_string());
        let (ok, errors) = leftovers::remove(&items, &backup);
        let _ = w.upgrade_in_event_loop(move |app| {
            back_to_list(&app);
            bird::swallow(
                &app,
                bird::PROGRAMS,
                errors.is_empty().then(|| if size > 0 { bird::ate(&fmt::size(size)) } else { fewer_leftovers(ok) }),
                true,
            );
            let g = app.global::<Programs>();
            let removed = fmt::counted(ok as u64, tx("leftover deleted", "resto borrado"), tx("leftovers deleted", "restos borrados"));
            if errors.is_empty() {
                g.set_message_kind(1);
                g.set_message(format!("{removed}.").into());
            } else {
                g.set_message_kind(2);
                let kept = fmt::counted(
                    errors.len() as u64,
                    tx("could not be deleted (it may be in use)", "no se pudo borrar (puede que esté en uso)"),
                    tx("could not be deleted (they may be in use)", "no se pudieron borrar (puede que estén en uso)"),
                );
                g.set_message(format!("{removed}, {kept}.").into());
            }
        });
    });
}

/// "3 fewer programs! Yum"
fn fewer_programs(n: usize) -> String {
    match (crate::i18n::lang(), n) {
        (crate::i18n::Lang::Es, 1) => "¡Un programa menos! Qué rico".into(),
        (crate::i18n::Lang::Es, n) => format!("¡{n} programas menos! Qué rico"),
        (crate::i18n::Lang::En, 1) => "One program less! Yum".into(),
        (crate::i18n::Lang::En, n) => format!("{n} fewer programs! Yum"),
    }
}

fn fewer_leftovers(n: usize) -> String {
    match (crate::i18n::lang(), n) {
        (crate::i18n::Lang::Es, 1) => "¡Un resto menos! Qué rico".into(),
        (crate::i18n::Lang::Es, n) => format!("¡{n} restos menos! Qué rico"),
        (crate::i18n::Lang::En, 1) => "One leftover less! Yum".into(),
        (crate::i18n::Lang::En, n) => format!("{n} fewer leftovers! Yum"),
    }
}

fn back_to_list(app: &AppWindow) {
    with(|s| {
        // What was ticked but not part of this uninstall stays ticked.
        let done: Vec<String> = s.queue.iter().map(|&i| s.all[i].key()).collect();
        s.checked.retain(|k| !done.contains(k));
        s.queue.clear();
        s.stuck.clear();
        s.leftovers.clear();
        s.left_checked.clear();
    });
    let g = app.global::<Programs>();
    g.set_working(false);
    g.set_ask_no_restore(false);
    load(app);
}

pub fn relocalize(app: &AppWindow) {
    app.global::<Programs>().set_message("".into());
    let state = app.global::<Programs>().get_state();
    if state == 1 {
        rebuild(app);
    } else if state == 3 {
        rebuild_leftovers(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_a_program() {
        assert!(matches(&fold("Minecraft"), "Minecraft Launcher", "Mojang"));
        assert!(matches(&fold("musica"), "Reproductor de Música", ""));
        assert!(matches(&fold("adobe reader"), "Acrobat Reader (64-bit)", "Adobe"));
        assert!(matches("", "Anything", ""));
        assert!(!matches("firefox", "Google Chrome", "Google"));
    }

    #[test]
    fn best_match_first() {
        // "x" must bring X, not every name with an x in it.
        let mut names = ["Firefox", "Media Xtra", "Xbox", "X"];
        names.sort_by_key(|n| rank("x", n));
        assert_eq!(names, ["X", "Xbox", "Media Xtra", "Firefox"]);
    }
}
