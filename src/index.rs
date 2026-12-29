//! Теги всей библиотеки для разделов «Исполнители», «Альбомы», «Жанры».
//! Кэш лежит в index.txt, перечитываются только новые и изменённые файлы.
use crate::{library, system};
use lofty::{file::TaggedFileExt, tag::{Accessor, ItemKey}};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicBool, Ordering}}};

#[derive(Clone, PartialEq)]
pub struct Entry { pub path: PathBuf, modified: u64, artist: String, owner: String, album: String, genre: String, disk: u32, track: u32 }

/// Группа: ключ экрана, название, подпись и треки по порядку.
pub struct Group { pub key: String, pub name: String, pub sub: String, pub tracks: Vec<PathBuf> }

static CACHE: Mutex<Option<Vec<Entry>>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);

pub fn scanning() -> bool { SCANNING.load(Ordering::Relaxed) }

pub fn is_list(view: &str) -> bool { matches!(view, "artists" | "albums" | "genres") }

/// Вкладка, к которой относится экран группы или списка групп.
pub fn section(view: &str) -> &str {
    match view.split_once(':') {
        Some(("artist", _)) => "artists",
        Some(("album", _)) => "albums",
        Some(("genre", _)) => "genres",
        _ => view,
    }
}

pub fn title(view: &str) -> Option<String> {
    let (kind, rest) = view.split_once(':')?;
    let name = rest.rsplit('\t').next().unwrap_or(rest);
    match kind {
        "artist" => Some(or(name, "Неизвестный исполнитель")),
        "genre" => Some(or(name, "Без жанра")),
        "album" => Some(name.into()),
        _ => None,
    }
}

fn or(v: &str, empty: &str) -> String { if v.is_empty() { empty.into() } else { v.into() } }

fn cached() -> Vec<Entry> {
    CACHE.lock().unwrap().get_or_insert_with(|| {
        system::read("index.txt").unwrap_or_default().lines().filter_map(|l| {
            let mut p = l.splitn(8, '\t');
            Some(Entry {
                modified: p.next()?.parse().ok()?, disk: p.next()?.parse().ok()?, track: p.next()?.parse().ok()?,
                artist: p.next()?.into(), owner: p.next()?.into(), album: p.next()?.into(), genre: p.next()?.into(),
                path: p.next()?.into(),
            })
        }).collect()
    }).clone()
}

fn read(path: PathBuf, modified: u64) -> Entry {
    let file = lofty::read_from_path(&path).ok();
    let tag = file.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    let clean = |v: &str| v.replace(['\t', '\n', '\r'], " ").trim().to_string();
    let mut artist = tag.and_then(|t| t.artist()).map(|v| clean(&v)).unwrap_or_default();
    if artist.is_empty() {
        // как в миксах: «Исполнитель - Название»
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        artist = stem.split_once(" - ").map(|(a, _)| clean(a)).unwrap_or_default();
    }
    Entry {
        modified,
        artist,
        owner: tag.and_then(|t| t.get_string(ItemKey::AlbumArtist)).map(clean).unwrap_or_default(),
        album: tag.and_then(|t| t.album()).map(|v| clean(&v)).unwrap_or_default(),
        genre: tag.and_then(|t| t.genre()).map(|v| clean(&v)).unwrap_or_default(),
        disk: tag.and_then(|t| t.disk()).unwrap_or(0),
        track: tag.and_then(|t| t.track()).unwrap_or(0),
        path,
    }
}

/// Сверяет кэш с папками в фоне; `done` вызывается, только если что-то изменилось.
pub fn refresh(done: fn()) {
    if SCANNING.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(move || {
        let old = cached();
        let known: HashMap<&Path, &Entry> = old.iter().map(|e| (e.path.as_path(), e)).collect();
        let new: Vec<Entry> = library::tracks("all").into_iter().map(|p| {
            let modified = p.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            match known.get(p.as_path()) {
                Some(e) if e.modified == modified => (*e).clone(),
                _ => read(p, modified),
            }
        }).collect();
        let changed = new != old;
        if changed {
            system::write("index.txt", new.iter().map(|e| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                e.modified, e.disk, e.track, e.artist, e.owner, e.album, e.genre, e.path.display())).collect());
            *CACHE.lock().unwrap() = Some(new);
        }
        SCANNING.store(false, Ordering::Relaxed);
        // и после пустого первого прохода нужно убрать надпись о чтении тегов
        if changed || old.is_empty() { let _ = slint::invoke_from_event_loop(done); }
    });
}

pub fn groups(view: &str) -> Vec<Group> {
    let kind = section(view);
    // ключ сортировки без учёта регистра и ключ, различающий альбомы
    let mut map: BTreeMap<(String, String), (String, String, Vec<Entry>)> = BTreeMap::new();
    for e in cached() {
        let (name, owner) = match kind {
            "artists" => (e.artist.clone(), String::new()),
            "genres" => (e.genre.clone(), String::new()),
            "albums" if !e.album.is_empty() => {
                // без «исполнителя альбома» одноимённые альбомы различаем по папке
                let owner = if e.owner.is_empty() { e.path.parent().unwrap_or(&e.path).display().to_string() } else { e.owner.clone() };
                (e.album.clone(), owner)
            }
            _ => continue,
        };
        let id = (name.to_lowercase(), owner.to_lowercase());
        map.entry(id).or_insert_with(|| (name, owner, Vec::new())).2.push(e);
    }
    map.into_values().map(|(name, owner, mut list)| {
        list.sort_by_cached_key(|e| {
            let file = e.path.file_name().map(|n| n.to_string_lossy().to_lowercase());
            let album = if kind == "albums" { String::new() } else { e.album.to_lowercase() };
            (album, e.disk, e.track, file)
        });
        let count = format!("треков: {}", list.len());
        let (key, title, sub) = match kind {
            "artists" => (format!("artist:{name}"), or(&name, "Неизвестный исполнитель"), count),
            "genres" => (format!("genre:{name}"), or(&name, "Без жанра"), count),
            _ => {
                let first = &list[0];
                let who = if !first.owner.is_empty() { first.owner.clone() }
                    else if list.iter().all(|e| e.artist == first.artist) { first.artist.clone() }
                    else { "Разные исполнители".into() };
                (format!("album:{owner}\t{name}"), name.clone(), who)
            }
        };
        Group { key, name: title, sub, tracks: list.into_iter().map(|e| e.path).collect() }
    }).collect()
}

pub fn tracks(view: &str) -> Vec<PathBuf> {
    let wanted = view.to_lowercase();
    groups(view).into_iter().find(|g| g.key.to_lowercase() == wanted).map_or_else(Vec::new, |g| g.tracks)
}
