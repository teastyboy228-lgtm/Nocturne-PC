//! Данные двухстрочных строк списка и шапка плейлиста. Теги читаются только для видимых строк.
use crate::{library, scan, smart, tags, with, Main, TrackInfo};
use lofty::file::AudioFile;
use std::{cell::RefCell, collections::HashMap, path::{Path, PathBuf}};

thread_local! {
    static INFO: RefCell<HashMap<PathBuf, (String, String, String, u64)>> = Default::default();
    /// Последний открытый список треков: для массового редактирования из «Редактора».
    static LAST: RefCell<String> = RefCell::new("all".into());
}

pub fn path(from: i32, id: i32) -> Option<PathBuf> {
    if from == 2 { return crate::homemix::mix().get(id as usize).cloned(); }
    with(|s| if from == 0 { s.view_items.get(id as usize).cloned() } else { s.files.get(id as usize).cloned() })
}

fn read(path: &Path) -> (String, String, String, u64) {
    INFO.with_borrow_mut(|cache| {
        if cache.len() > 1000 { cache.clear(); }
        cache.entry(path.into()).or_insert_with(|| {
            let [title, artist, album] = tags::fields(path);
            let secs = lofty::read_from_path(path).map_or(0, |f| f.properties().duration().as_secs());
            // без тегов берём «Исполнитель - Название» из имени файла
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let split = stem.split_once(" - ");
            let title = if title.is_empty() { split.map_or(stem.as_str(), |p| p.1).to_string() } else { title };
            let artist = if artist.is_empty() { split.map_or("Неизвестный исполнитель", |p| p.0).to_string() } else { artist };
            (title, artist, album, secs)
        }).clone()
    })
}

/// Сбросить после правки тегов.
pub fn forget() { INFO.with_borrow_mut(|c| c.clear()); }

pub fn info(from: i32, id: i32) -> TrackInfo {
    let Some(p) = path(from, id) else { return Default::default() };
    let (title, artist, album, secs) = read(&p);
    let plays = library::stats().get(&p).map_or(0, |v| v.0);
    let stars = smart::ratings().get(&p).map_or_else(String::new, |&n| format!("  {}", smart::stars(n)));
    TrackInfo {
        title: title.into(),
        sub: format!("{artist}  •  прослушиваний: {plays}{stars}").into(),
        album: album.into(),
        time: if secs == 0 { Default::default() } else { format!("{}:{:02}", secs / 60, secs % 60).into() },
    }
}

/// Запоминает список и заполняет шапку открытого плейлиста.
pub fn header(w: &Main, view: &str, items: &[PathBuf]) {
    if !items.is_empty() { LAST.with_borrow_mut(|l| *l = view.into()); }
    if !view.starts_with("playlists/") { return; }
    let known = scan::cache();
    let secs: u64 = items.iter().filter_map(|p| known.get(p)).sum();
    let time = if secs == 0 { String::new() } else { format!("  •  {} ч {} мин", secs / 3600, secs / 60 % 60) };
    w.set_pl_info(format!("Треков: {}{time}", items.len()).into());
    w.set_pl_cover(items.first().map_or_else(|| crate::plcover::of(view), |p| crate::plcover::cover(view, p)));
    if items.iter().any(|p| !known.contains_key(p)) { scan::start(false); }
}

pub fn last() -> String { LAST.with_borrow(|l| l.clone()) }
