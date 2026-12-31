//! Папки, избранное, история и плейлисты: обычные текстовые файлы (пути по строкам).
use crate::{is_audio, system};
use std::{collections::HashMap, path::{Path, PathBuf}};

pub fn list(name: &str) -> Vec<PathBuf> {
    system::read(name).unwrap_or_default().lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(PathBuf::from).collect()
}

pub fn save(name: &str, items: &[PathBuf]) {
    system::write(name, items.iter().map(|p| format!("{}\n", p.display())).collect());
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), out),
            Ok(t) if t.is_file() && is_audio(&e.path()) => out.push(e.path()),
            _ => {}
        }
    }
}

/// Треки по ключу источника: "all", "fav", "history" или имя файла плейлиста.
pub fn tracks(key: &str) -> Vec<PathBuf> {
    let mut items = match key {
        "all" => {
            let mut out = Vec::new();
            for dir in list("folders.txt") { walk(&dir, &mut out); }
            out.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            out.dedup();
            crate::hidden::filter(&mut out);
            out
        }
        "fav" => list("favorites.txt"),
        "top" | "old" | "new" => mix(key),
        "history" => list("history.txt"),
        "dups" => crate::hidden::duplicates(),
        k if k.starts_with("filter:") => crate::filters::tracks(k),
        k if k.starts_with("smart:") => crate::smart::tracks(&k[6..]),
        k if k.starts_with("artist:") || k.starts_with("album:") || k.starts_with("genre:") => crate::index::tracks(k),
        k if k.starts_with("dir:") => {
            let mut out = Vec::new();
            walk(Path::new(&k[4..]), &mut out);
            crate::hidden::filter(&mut out);
            out.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            out
        }
        file => list(file),
    };
    items.retain(|p| p.is_file());
    items
}

pub fn remember(path: &Path) {
    let mut h = list("history.txt");
    h.retain(|p| p != path);
    h.insert(0, path.into());
    h.truncate(200);
    save("history.txt", &h);
}

pub fn playlist_file(name: &str) -> Option<String> {
    let clean: String = name.chars().filter(|c| !r#"\/:*?"<>|."#.contains(*c)).collect();
    (!clean.trim().is_empty()).then(|| format!("playlists/{}.m3u8", clean.trim()))
}

pub fn playlists() -> Vec<String> {
    let Some(dir) = system::file("playlists") else { return Vec::new() };
    let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| e.path().file_stem().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Статистика: путь -> (число прослушиваний, время последнего).
pub fn stats() -> HashMap<PathBuf, (u32, u64)> {
    system::read("stats.txt").unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.splitn(3, '\t');
        let (n, at) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        Some((PathBuf::from(p.next()?), (n, at)))
    }).collect()
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn count(path: &Path) {
    let mut all = stats();
    let e = all.entry(path.into()).or_default();
    *e = (e.0 + 1, now());
    system::write("stats.txt", all.iter().map(|(p, (n, at))| format!("{n}\t{at}\t{}\n", p.display())).collect());
}

/// Миксы: часто слушаемое, давно не слушанное, новые файлы.
fn mix(key: &str) -> Vec<PathBuf> {
    let st = stats();
    let mut items = if key == "top" { st.keys().cloned().collect() } else { tracks("all") };
    match key {
        "top" => items.sort_by_key(|p| std::cmp::Reverse(st[p].0)),
        "old" => items.sort_by_key(|p| st.get(p).map_or(0, |v| v.1)),
        _ => items.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())),
    }
    items.truncate(50);
    items
}

/// Год выпуска из тегов (0 — не указан). Запоминается, чтобы не читать файлы заново при каждой сортировке.
pub fn year(path: &std::path::Path) -> u32 {
    use lofty::{file::TaggedFileExt, tag::ItemKey};
    static YEARS: std::sync::Mutex<Option<std::collections::HashMap<std::path::PathBuf, u32>>> = std::sync::Mutex::new(None);
    let mut years = YEARS.lock().unwrap();
    *years.get_or_insert_default().entry(path.into()).or_insert_with(|| {
        let Ok(file) = lofty::read_from_path(path) else { return 0 };
        let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else { return 0 };
        tag.get_string(ItemKey::RecordingDate).or_else(|| tag.get_string(ItemKey::Year)).and_then(|d| d.get(..4)?.parse().ok()).unwrap_or(0)
    })
}
