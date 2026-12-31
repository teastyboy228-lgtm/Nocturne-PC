//! Порядок в списках и действия над несколькими треками.
use crate::*;
use std::{cell::RefCell, collections::{HashMap, HashSet}};

#[derive(Default)]
struct Selection { on: bool, picked: HashSet<PathBuf>, rows: Vec<PathBuf> }

thread_local! { static SELECTION: RefCell<Selection> = RefCell::default(); }

/// Режим и обратный порядок, свои для каждого списка. 0 — как есть.
pub fn sort_of(view: &str) -> (u8, bool) {
    system::read("sort.txt").unwrap_or_default().lines()
        .filter_map(|l| l.split_once('\t'))
        .find(|(_, v)| *v == view)
        .and_then(|(m, _)| m.parse::<i32>().ok())
        .map_or((0, false), |m| (m.unsigned_abs().min(5) as u8, m < 0))
}

/// Повторный выбор того же порядка переворачивает его.
fn choose(view: &str, mode: u8) {
    let (old, reverse) = sort_of(view);
    let reverse = old == mode && !reverse && mode != 0;
    let mut lines: Vec<String> = system::read("sort.txt").unwrap_or_default().lines()
        .filter(|l| l.split_once('\t').is_some_and(|v| v.1 != view)).map(String::from).collect();
    if mode != 0 { lines.push(format!("{}{mode}\t{view}", if reverse { "-" } else { "" })); }
    system::write("sort.txt", lines.join("\n"));
}

/// 1 название, 2 исполнитель, 3 новые, 4 оценка, 5 прослушивания.
pub fn sort(items: &mut [PathBuf], view: &str) {
    let (mode, reverse) = sort_of(view);
    let name = |p: &Path| stem(p).to_lowercase();
    match mode {
        6 => items.sort_by_cached_key(|p| (crate::tags::fields(p)[2].to_lowercase(), name(p))),
        7 => items.sort_by_cached_key(|p| (std::cmp::Reverse(crate::library::year(p)), name(p))),
        1 => items.sort_by_cached_key(|p| name(p)),
        2 => {
            let known = index::artists_genres();
            items.sort_by_cached_key(|p| {
                let tagged = known.get(p).map(|v| v.0.to_lowercase()).filter(|a| !a.is_empty());
                let artist = tagged.unwrap_or_else(|| name(p).split_once(" - ").map_or_else(String::new, |v| v.0.into()));
                (artist, name(p))
            });
        }
        3 => items.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())),
        4 => {
            let rated = smart::ratings();
            items.sort_by_key(|p| std::cmp::Reverse(rated.get(p).copied().unwrap_or(0)));
        }
        5 => {
            let stats: HashMap<_, _> = library::stats();
            items.sort_by_key(|p| std::cmp::Reverse(stats.get(p).map_or(0, |v| v.0)));
        }
        _ => return,
    }
    if reverse { items.reverse(); }
}

/// Отмеченные треки в порядке списка.
pub fn picked() -> Vec<PathBuf> {
    with(|s| SELECTION.with_borrow(|sel| s.view_items.iter().filter(|p| sel.picked.contains(*p)).cloned().collect()))
}

pub fn reset() {
    SELECTION.with_borrow_mut(|s| *s = Selection::default());
}

/// Показывает режим выделения и порядок текущего списка.
pub fn show(s: &State) {
    let Some(w) = &s.window else { return };
    let (mode, reverse) = sort_of(&s.view);
    w.set_sort_mode(mode as i32);
    w.set_sort_reverse(reverse);
    SELECTION.with_borrow_mut(|sel| {
        sel.picked.retain(|p| s.view_items.contains(p));
        sel.rows = if sel.on { s.view_items.iter().filter(|p| stem(p).to_lowercase().contains(&s.query)).cloned().collect() } else { Vec::new() };
        w.set_selecting(sel.on);
        w.set_picked(sel.picked.len() as i32);
        w.set_pick_rows(model(sel.rows.iter().map(|p| Pick { name: stem(p), note: "".into(), on: sel.picked.contains(p) }).collect()));
    });
}

pub fn action(what: slint::SharedString, index: i32, arg: slint::SharedString) {
    match what.as_str() {
        "sort" => {
            let view = with(|s| s.view.clone());
            choose(&view, index.clamp(0, 7) as u8);
            return open_view(view);
        }
        "mode" => SELECTION.with_borrow_mut(|s| {
            s.on = !s.on;
            s.picked.clear();
        }),
        "toggle" => SELECTION.with_borrow_mut(|s| {
            let Some(path) = s.rows.get(index as usize).cloned() else { return };
            if !s.picked.remove(&path) { s.picked.insert(path); }
        }),
        "all" => SELECTION.with_borrow_mut(|s| {
            if index == 1 { let rows = s.rows.clone(); s.picked.extend(rows); } else { s.picked.clear(); }
        }),
        _ => {
            let items = picked();
            if items.is_empty() { return; }
            match what.as_str() {
                "play" => {
                    with(|s| {
                        s.source = queue::FILE.into();
                        library::save(queue::FILE, &items);
                        s.files = items.clone();
                        s.index = 0;
                        s.resume = None;
                        reorder(s);
                        if let Some(w) = &s.window { fill_queue(s, w); }
                    });
                    start();
                }
                "hide" => {
                    crate::hidden::add(&items);
                    with(|s| { s.mixes.clear(); s.stale.clear(); if let Some(w) = &s.window { w.set_hidden_count(crate::hidden::count() as i32); } });
                }
                "next" => queue::add_many(&items, true),
                "last" => queue::add_many(&items, false),
                "fav" => with(|s| {
                    for p in &items {
                        if !s.favs.contains(p) { s.favs.push(p.clone()); }
                    }
                    library::save("favorites.txt", &s.favs);
                }),
                "list" => {
                    let Some(file) = library::playlist_file(&arg) else { return };
                    let mut list = library::list(&file);
                    for p in &items {
                        if !list.contains(p) { list.push(p.clone()); }
                    }
                    library::save(&file, &list);
                    with(|s| if let Some(w) = &s.window { show_sidebar(w); });
                }
                "unlist" => {
                    let view = with(|s| s.view.clone());
                    if !view.starts_with("playlists/") { return; }
                    let mut list = library::list(&view);
                    list.retain(|p| !items.contains(p));
                    library::save(&view, &list);
                    reset();
                    return open_view(view);
                }
                "tags" => return bulk::action("open".into(), 0),
                _ => return,
            }
            reset();
            update();
        }
    }
    with(|s| show(s));
}
