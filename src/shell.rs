//! Своя рамка окна и выбор жанра в библиотеке.
use crate::{index, library, with};
use slint::{ComponentHandle, winit_030::{winit::window::ResizeDirection, WinitWindowAccessor}};
use std::{collections::HashSet, path::PathBuf, sync::Mutex};

/// Команды кнопок заголовка и перетаскивание краёв.
pub fn window(command: &str) {
    let Some(w) = with(|s| s.window.as_ref().map(ComponentHandle::clone_strong)) else { return };
    if command == "close" {
        // тот же путь, что и у системной кнопки: в трей или выход
        return w.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    }
    w.window().with_winit_window(|win| {
        use ResizeDirection::*;
        match command {
            "drag" => { let _ = win.drag_window(); }
            "min" => win.set_minimized(true),
            "max" => win.set_maximized(!win.is_maximized()),
            _ => {
                let side = match command { "n" => North, "s" => South, "w" => West, "e" => East, "nw" => NorthWest, "ne" => NorthEast, "sw" => SouthWest, _ => SouthEast };
                let _ = win.drag_resize_window(side);
            }
        }
    });
}

static GENRE: Mutex<String> = Mutex::new(String::new());

pub fn genre() -> String { GENRE.lock().unwrap().clone() }

pub fn set_genre(name: &str) { *GENRE.lock().unwrap() = name.into(); }

/// Названия жанров для меню (после чтения тегов).
pub fn genres() -> Vec<slint::SharedString> { index::groups("genres").into_iter().map(|g| g.name.into()).collect() }

fn chosen() -> Option<HashSet<PathBuf>> {
    let name = genre();
    if name.is_empty() { return None; }
    Some(index::groups("genres").into_iter().find(|g| g.name == name).map(|g| g.tracks.into_iter().collect()).unwrap_or_default())
}

/// Отбор по жанру для списка треков и альбомов.
pub fn keep_tracks(view: &str, items: &mut Vec<PathBuf>) {
    if view != "all" && !view.starts_with("filter:") { return; }
    if let Some(set) = chosen() { items.retain(|p| set.contains(p)); }
}

/// Сортировка альбомов: 2 — исполнитель, 7 — год, 3 — дата добавления, иначе по названию.
pub fn arrange(view: &str, groups: &mut Vec<index::Group>) {
    if view != "albums" { return; }
    if let Some(set) = chosen() { groups.retain(|g| g.tracks.iter().any(|p| set.contains(p))); }
    let (mode, reverse) = crate::select::sort_of(view);
    match mode {
        2 => groups.sort_by_cached_key(|g| g.sub.to_lowercase()),
        3 => groups.sort_by_cached_key(|g| std::cmp::Reverse(g.tracks.iter().filter_map(|p| p.metadata().and_then(|m| m.modified()).ok()).max())),
        7 => groups.sort_by_cached_key(|g| std::cmp::Reverse(g.tracks.first().map_or(0, |p| library::year(p)))),
        _ => {}
    }
    if reverse { groups.reverse(); }
}
