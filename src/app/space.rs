//! "Space" page: drive list, scanning, ring chart and contents list.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use super::{bird, model, rgb};
use crate::i18n::tx;
use crate::scan::{self, Method, Progress, ScanError};
use crate::sunburst::{self, Hit};
use crate::tree::Tree;
use crate::{fmt, sys, AppWindow, Crumb, DriveItem, EntryItem, Segment, Space, Theme};

#[derive(Default)]
struct State {
    tree: Option<Tree>,
    focus: u32,
    segments: Vec<sunburst::Segment>,
    colors: Vec<(u8, u8, u8)>,
    entries: Vec<u32>,
    hovered: Option<usize>,
    progress: Option<Arc<Progress>>,
    started: Option<Instant>,
    target: Option<PathBuf>,
    method: Option<Method>,
    seconds: f64,
    timer: Option<slint::Timer>,
    // What each drive last answered, and the ones that have not answered yet.
    drives: Vec<sys::Drive>,
    asking: HashSet<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn init(app: &AppWindow) {
    let g = app.global::<Space>();
    g.set_admin(sys::is_admin());
    refresh_drives(app);

    let w = app.as_weak();
    g.on_scan_drive(move |path| {
        if let Some(app) = w.upgrade() {
            start_scan(&app, PathBuf::from(path.as_str()));
        }
    });
    let w = app.as_weak();
    g.on_scan_folder(move || {
        let Some(app) = w.upgrade() else { return };
        if let Some(dir) = sys::pick_folder(tx("Choose a folder to analyze", "Elige una carpeta para analizar")) {
            start_scan(&app, dir);
        }
    });
    let w = app.as_weak();
    g.on_cancel_scan(move || {
        with(|s| {
            if let Some(p) = &s.progress {
                p.cancel.store(true, Ordering::Relaxed);
            }
        });
        if let Some(app) = w.upgrade() {
            app.global::<Space>().set_state(0);
        }
    });
    let w = app.as_weak();
    g.on_new_scan(move || {
        let Some(app) = w.upgrade() else { return };
        with(|s| {
            s.tree = None;
            s.segments.clear();
            s.entries.clear();
        });
        let g = app.global::<Space>();
        g.set_segments(model(Vec::new()));
        g.set_entries(model(Vec::new()));
        g.set_message("".into());
        g.set_state(0);
        refresh_drives(&app);
    });
    let w = app.as_weak();
    g.on_rescan(move || {
        let Some(app) = w.upgrade() else { return };
        if let Some(t) = with(|s| s.target.clone()) {
            start_scan(&app, t);
        }
    });
    let w = app.as_weak();
    g.on_chart_hover(move |x, y| {
        if let Some(app) = w.upgrade() {
            let hit = with(|s| sunburst::hit_test(&s.segments, x, y));
            set_hover(&app, if let Hit::Segment(i) = hit { Some(i) } else { None });
        }
    });
    let w = app.as_weak();
    g.on_chart_leave(move || {
        if let Some(app) = w.upgrade() {
            set_hover(&app, None);
        }
    });
    let w = app.as_weak();
    g.on_chart_click(move |x, y| {
        let Some(app) = w.upgrade() else { return };
        let hit = with(|s| sunburst::hit_test(&s.segments, x, y));
        match hit {
            Hit::Center => go_up(&app),
            Hit::Segment(i) => {
                let target = with(|s| {
                    let tree = s.tree.as_ref()?;
                    let node = s.segments[i].node;
                    Some(if tree.is_dir(node) { (node, None) } else { (tree.parent(node)?, Some(node)) })
                });
                if let Some((focus, select)) = target {
                    set_focus(&app, focus);
                    if let Some(node) = select {
                        let idx = with(|s| s.entries.iter().position(|&e| e == node));
                        app.global::<Space>().set_selected(idx.map_or(-1, |i| i as i32));
                    }
                }
            }
            Hit::Nothing => {}
        }
    });
    let w = app.as_weak();
    g.on_entry_hover(move |id| {
        let Some(app) = w.upgrade() else { return };
        let idx = if id < 0 {
            None
        } else {
            with(|s| s.segments.iter().position(|seg| seg.depth == 1 && seg.node == id as u32))
        };
        set_hover(&app, idx);
    });
    let w = app.as_weak();
    g.on_go_up(move || {
        if let Some(app) = w.upgrade() {
            go_up(&app);
        }
    });
    let w = app.as_weak();
    g.on_open_crumb(move |id| {
        if let Some(app) = w.upgrade() {
            set_focus(&app, id as u32);
        }
    });
    let w = app.as_weak();
    g.on_open_entry(move |id| {
        if let Some(app) = w.upgrade() {
            set_focus(&app, id as u32);
        }
    });
    g.on_reveal_entry(move |id| {
        if let Some(path) = with(|s| s.tree.as_ref().map(|t| t.path(id as u32))) {
            sys::reveal(&path);
        }
    });
    let w = app.as_weak();
    g.on_trash_entry(move |id| {
        let Some(app) = w.upgrade() else { return };
        trash(&app, id as u32);
    });
    let w = app.as_weak();
    g.on_dismiss_message(move || {
        if let Some(app) = w.upgrade() {
            app.global::<Space>().set_message("".into());
        }
    });
}

/// Back on the page: free space and plugged-in drives may have changed.
pub fn entered(app: &AppWindow) {
    if app.global::<Space>().get_state() == 0 {
        refresh_drives(app);
    }
}

/// Asks every drive in the background, each on its own thread: an empty card
/// reader takes 10 seconds to answer and must not hold up the window nor the
/// other drives. The list keeps the last answers meanwhile.
fn refresh_drives(app: &AppWindow) {
    let roots = sys::drive_roots();
    let ask: Vec<String> = with(|s| {
        s.drives.retain(|d| roots.contains(&d.root));
        roots.into_iter().filter(|r| s.asking.insert(r.clone())).collect()
    });
    show_drives(app);
    for root in ask {
        let w = app.as_weak();
        std::thread::spawn(move || {
            let answer = sys::drive(&root);
            let _ = w.upgrade_in_event_loop(move |app| {
                with(|s| {
                    s.asking.remove(&root);
                    s.drives.retain(|d| d.root != root);
                    s.drives.extend(answer);
                    s.drives.sort_by(|a, b| a.root.cmp(&b.root));
                });
                show_drives(&app);
            });
        });
    }
}

fn show_drives(app: &AppWindow) {
    let admin = sys::is_admin();
    let items: Vec<DriveItem> = with(|s| s.drives.clone())
        .into_iter()
        .map(|d| {
            let letter = d.root.trim_end_matches('\\');
            let name = if d.label.is_empty() {
                if d.removable {
                    tx("Removable drive", "Unidad extraíble").to_string()
                } else {
                    tx("Local Disk", "Disco local").to_string()
                }
            } else {
                d.label.clone()
            };
            let title = if cfg!(windows) { format!("{name} ({letter})") } else { format!("{name} — {}", d.root) };
            let detail = format!(
                "{} {} {}",
                fmt::size(d.free),
                tx("free of", "libres de"),
                fmt::size(d.total)
            );
            DriveItem {
                path: d.root.clone().into(),
                title: title.into(),
                detail: detail.into(),
                used_fraction: if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 },
                fast: cfg!(windows) && admin && d.filesystem.eq_ignore_ascii_case("NTFS"),
            }
        })
        .collect();
    app.global::<Space>().set_drives(model(items));
}

fn start_scan(app: &AppWindow, target: PathBuf) {
    let progress = Arc::new(Progress::default());
    let g = app.global::<Space>();
    g.set_state(1);
    g.set_message("".into());
    bird::quiet(app, bird::SPACE);
    g.set_selected(-1);
    g.set_scan_target(target.display().to_string().into());
    g.set_scan_files("0".into());
    g.set_scan_size(fmt::size(0).into());
    g.set_scan_elapsed("".into());

    let started = Instant::now();
    let timer = slint::Timer::default();
    let w = app.as_weak();
    let p = progress.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(app) = w.upgrade() else { return };
        let g = app.global::<Space>();
        g.set_scan_files(fmt::count(p.files.load(Ordering::Relaxed)).into());
        g.set_scan_size(fmt::size(p.bytes.load(Ordering::Relaxed)).into());
        g.set_scan_elapsed(fmt::duration(started.elapsed().as_secs_f64()).into());
    });
    with(|s| {
        if let Some(old) = s.progress.replace(progress.clone()) {
            old.cancel.store(true, Ordering::Relaxed);
        }
        s.started = Some(started);
        s.target = Some(target.clone());
        s.timer = Some(timer);
        s.tree = None;
    });

    let w = app.as_weak();
    std::thread::spawn(move || {
        let result = scan::scan(&target, &progress);
        let seconds = started.elapsed().as_secs_f64();
        let _ = w.upgrade_in_event_loop(move |app| {
            // Ignore results of a scan that was replaced or cancelled.
            let current = with(|s| s.progress.as_ref().is_some_and(|p| Arc::ptr_eq(p, &progress)));
            if !current {
                return;
            }
            with(|s| s.timer = None);
            let g = app.global::<Space>();
            match result {
                Ok(r) => {
                    with(|s| {
                        s.method = Some(r.method);
                        s.seconds = seconds;
                        s.focus = r.tree.root();
                        s.tree = Some(r.tree);
                    });
                    update_summary(&app);
                    g.set_state(2);
                    let root = with(|s| s.focus);
                    set_focus(&app, root);
                }
                Err(ScanError::Cancelled) => g.set_state(0),
                Err(ScanError::Io(e)) => {
                    g.set_state(0);
                    bird::flutter(&app, bird::SPACE);
                    g.set_message_kind(3);
                    g.set_message(format!("{} {e}", tx("Could not analyze:", "No se pudo analizar:")).into());
                }
            }
        });
    });
}

fn update_summary(app: &AppWindow) {
    let g = app.global::<Space>();
    let (method, seconds, files, total) = with(|s| {
        let t = s.tree.as_ref();
        (s.method, s.seconds, t.map_or(0, |t| t.files(t.root())), t.map_or(0, |t| t.size(t.root())))
    });
    g.set_total(fmt::size(total).into());
    let fast = method == Some(Method::Mft);
    g.set_fast_method(fast);
    g.set_method(if fast { tx("Fast scan (MFT)", "Análisis rápido (MFT)") } else { tx("Standard scan", "Análisis normal") }.into());
    g.set_summary(
        format!("{} · {}", files_label(files), fmt::duration(seconds)).into(),
    );
}

fn files_label(n: u32) -> String {
    fmt::counted(n as u64, tx("file", "archivo"), tx("files", "archivos"))
}

/// Share of the folder being looked at and, for folders, how many files.
fn detail_for(tree: &Tree, node: u32, parent_size: u64) -> String {
    let share = fmt::percent(tree.size(node) as f64 / parent_size.max(1) as f64);
    if tree.is_dir(node) {
        format!("{share} · {}", files_label(tree.files(node)))
    } else {
        share
    }
}

/// Recomputes the chart and the list for the focused folder.
fn set_focus(app: &AppWindow, focus: u32) {
    let dark = app.global::<Theme>().get_dark();
    let g = app.global::<Space>();
    let rendered = with(|s| {
        let tree = s.tree.as_ref()?;
        s.focus = focus;
        s.hovered = None;
        s.segments = sunburst::layout(tree, focus);
        s.colors = vec![(0, 0, 0); s.segments.len()];
        // Branch rank = position of the first-ring ancestor among first-ring segments.
        let mut rank_of: HashMap<usize, usize> = HashMap::new();
        let mut next = 0;
        for (i, seg) in s.segments.iter().enumerate() {
            if seg.depth == 1 {
                rank_of.insert(i, next);
                next += 1;
            }
        }
        for (i, seg) in s.segments.iter().enumerate() {
            let rank = rank_of.get(&seg.branch).copied().unwrap_or(0);
            s.colors[i] = sunburst::color(rank, seg.depth, tree.is_dir(seg.node), dark);
        }
        let segs: Vec<Segment> = s
            .segments
            .iter()
            .zip(&s.colors)
            .map(|(seg, c)| Segment { commands: sunburst::path_commands(seg).into(), color: rgb(*c) })
            .collect();

        // Contents list: every child, largest first (capped for huge folders).
        let size = tree.size(focus);
        let first_ring: HashMap<u32, (u8, u8, u8)> = s
            .segments
            .iter()
            .zip(&s.colors)
            .filter(|(seg, _)| seg.depth == 1)
            .map(|(seg, c)| (seg.node, *c))
            .collect();
        let grey = if dark { (110, 110, 110) } else { (170, 170, 170) };
        s.entries = tree.children(focus).take(5000).collect();
        let entries: Vec<EntryItem> = s
            .entries
            .iter()
            .map(|&c| EntryItem {
                id: c as i32,
                name: tree.name(c).into(),
                size: fmt::size(tree.size(c)).into(),
                fraction: (tree.size(c) as f64 / size.max(1) as f64) as f32,
                is_dir: tree.is_dir(c),
                detail: detail_for(tree, c, size).into(),
                color: rgb(first_ring.get(&c).copied().unwrap_or(grey)),
            })
            .collect();
        let crumbs: Vec<Crumb> = tree
            .ancestry(focus)
            .into_iter()
            .map(|a| Crumb {
                id: a as i32,
                name: if a == tree.root() { tree.path(a).display().to_string() } else { tree.name(a).to_string() }
                    .into(),
            })
            .collect();
        Some((segs, entries, crumbs, tree.parent(focus).is_some()))
    });
    let Some((segs, entries, crumbs, can_up)) = rendered else { return };
    g.set_segments(model(segs));
    g.set_entries(model(entries));
    g.set_crumbs(model(crumbs));
    g.set_can_go_up(can_up);
    g.set_selected(-1);
    g.set_hovered(-1);
    reset_center(app);
}

fn reset_center(app: &AppWindow) {
    let g = app.global::<Space>();
    let info = with(|s| {
        let t = s.tree.as_ref()?;
        let name = if s.focus == t.root() { t.path(s.focus).display().to_string() } else { t.name(s.focus).to_string() };
        Some((name, fmt::size(t.size(s.focus)), files_label(t.files(s.focus))))
    });
    if let Some((name, size, detail)) = info {
        g.set_center_title(name.into());
        g.set_center_size(size.into());
        g.set_center_detail(detail.into());
    }
}

fn set_hover(app: &AppWindow, idx: Option<usize>) {
    let changed = with(|s| {
        let changed = s.hovered != idx;
        s.hovered = idx;
        changed
    });
    if !changed {
        return;
    }
    let g = app.global::<Space>();
    g.set_hovered(idx.map_or(-1, |i| i as i32));
    match idx {
        None => reset_center(app),
        Some(i) => {
            let info = with(|s| {
                let t = s.tree.as_ref()?;
                let node = s.segments.get(i)?.node;
                let detail = detail_for(t, node, t.size(s.focus));
                Some((t.name(node).to_string(), fmt::size(t.size(node)), detail))
            });
            if let Some((name, size, detail)) = info {
                g.set_center_title(name.into());
                g.set_center_size(size.into());
                g.set_center_detail(detail.into());
            }
        }
    }
}

fn go_up(app: &AppWindow) {
    if let Some(p) = with(|s| s.tree.as_ref().and_then(|t| t.parent(s.focus))) {
        set_focus(app, p);
    }
}

fn trash(app: &AppWindow, id: u32) {
    let Some((path, size)) = with(|s| s.tree.as_ref().map(|t| (t.path(id), t.size(id)))) else { return };
    app.global::<Space>().set_trashing(true);
    app.global::<Space>().set_message("".into());
    bird::chew(app);
    let w = app.as_weak();
    std::thread::spawn(move || {
        let result = sys::recycle(std::slice::from_ref(&path));
        let _ = w.upgrade_in_event_loop(move |app| {
            let g = app.global::<Space>();
            g.set_trashing(false);
            bird::swallow(&app, bird::SPACE, result.is_ok().then(|| bird::ate(&fmt::size(size))), false);
            match result {
                Ok(()) => {
                    let focus = with(|s| {
                        let mut track = [s.focus];
                        s.tree.as_mut()?.remove(id, &mut track);
                        Some(track[0])
                    });
                    if let Some(f) = focus {
                        set_focus(&app, f);
                    }
                    update_summary(&app);
                    g.set_message_kind(1);
                    g.set_message(
                        format!(
                            "{} {}",
                            tx("Moved to the Recycle Bin. Space you will recover when you empty it:", "Movido a la Papelera. Espacio que recuperarás al vaciarla:"),
                            fmt::size(size)
                        )
                        .into(),
                    );
                }
                Err(e) => {
                    g.set_message_kind(3);
                    g.set_message(format!("{} {e}", tx("Could not delete:", "No se pudo borrar:")).into());
                }
            }
        });
    });
}

pub fn relocalize(app: &AppWindow) {
    app.global::<Space>().set_message("".into());
    show_drives(app);
    if with(|s| s.tree.is_some()) {
        update_summary(app);
        recolor(app);
    }
}

/// Rebuilds the chart and the list, keeping the selection (after a change of
/// theme or language).
pub fn recolor(app: &AppWindow) {
    if with(|s| s.tree.is_some()) && app.global::<Space>().get_state() == 2 {
        let selected = app.global::<Space>().get_selected();
        let f = with(|s| s.focus);
        set_focus(app, f);
        app.global::<Space>().set_selected(selected);
    }
}
