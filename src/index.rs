//! Теги всей библиотеки для разделов «Исполнители», «Альбомы», «Жанры».
//! Кэш лежит в index.txt, перечитываются только новые и изменённые файлы.
use crate::{auto, genres, library, system};
use lofty::{config::ParseOptions, file::TaggedFileExt, probe::Probe, tag::{Accessor, ItemKey}};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}}};

#[derive(Clone, PartialEq)]
pub struct Entry { pub path: PathBuf, modified: u64, artist: String, owner: String, album: String, genre: String, disk: u32, track: u32 }

/// Группа: ключ экрана, название, подпись и треки по порядку.
pub struct Group { pub key: String, pub name: String, pub sub: String, pub tracks: Vec<PathBuf> }

static CACHE: Mutex<Option<Vec<Entry>>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);

static ANNOUNCED: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

pub fn scanning() -> bool { SCANNING.load(Ordering::Relaxed) }

/// (прочитано, всего) для файлов, которые сейчас читаются заново.
pub fn progress() -> (usize, usize) { (DONE.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed)) }

pub fn is_list(view: &str) -> bool { matches!(view, "artists" | "albums" | "genres") }

/// Вкладка, к которой относится экран группы или списка групп.
pub fn section(view: &str) -> &str {
    match view.split_once(':') {
        Some(("artist", _)) => "artists",
        Some(("album", _)) => "albums",
        Some(("genre", _)) => "genres",
        Some(("filter", _)) => "all",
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

/// Треки, у которых нет исполнителя, альбома или жанра.
pub fn untagged() -> std::collections::HashSet<PathBuf> {
    cached().into_iter().filter(|e| e.artist.is_empty() || e.album.is_empty() || e.genre.is_empty()).map(|e| e.path).collect()
}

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

fn save(all: &[Entry]) {
    system::write("index.txt", all.iter().map(|e| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        e.modified, e.disk, e.track, e.artist, e.owner, e.album, e.genre, e.path.display())).collect());
}

fn read(path: PathBuf, modified: u64) -> Entry {
    // обложки и длительность здесь не нужны, без них чтение заметно легче
    let options = ParseOptions::new().read_cover_art(false).read_properties(false);
    let file = Probe::open(&path).ok().and_then(|p| p.options(options).read().ok());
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

/// Читает теги в несколько потоков; `progress` зовётся по ходу дела.
fn read_all(jobs: &[(usize, PathBuf, u64)], progress: fn()) -> Vec<(usize, Entry)> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 8);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(|| {
            let mut out = Vec::new();
            while let Some((at, path, modified)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                out.push((*at, read(path.clone(), *modified)));
                if (DONE.fetch_add(1, Ordering::Relaxed) + 1) % 25 == 0 { let _ = slint::invoke_from_event_loop(progress); }
            }
            out
        })).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    })
}

/// Сверяет кэш с папками в фоне; `done` вызывается, только если что-то изменилось.
pub fn refresh(done: fn(), progress: fn()) {
    if SCANNING.swap(true, Ordering::Relaxed) { return; }
    DONE.store(0, Ordering::Relaxed);
    TOTAL.store(0, Ordering::Relaxed);
    std::thread::spawn(move || {
        let old = cached();
        let known: HashMap<&Path, &Entry> = old.iter().map(|e| (e.path.as_path(), e)).collect();
        let mut kept = Vec::new();
        let mut jobs = Vec::new();
        for (at, p) in library::tracks("all").into_iter().enumerate() {
            let modified = p.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            match known.get(p.as_path()) {
                Some(e) if e.modified == modified => kept.push((at, (*e).clone())),
                _ => jobs.push((at, p, modified)),
            }
        }
        TOTAL.store(jobs.len(), Ordering::Relaxed);
        kept.extend(read_all(&jobs, progress));
        kept.sort_by_key(|e| e.0);
        let new: Vec<Entry> = kept.into_iter().map(|e| e.1).collect();
        let changed = new != old;
        if changed {
            save(&new);
            *CACHE.lock().unwrap() = Some(new);
        }
        SCANNING.store(false, Ordering::Relaxed);
        // после первого прохода убираем надпись, даже если музыки нет; повторно не зовём,
        // иначе пустая библиотека перечитывалась бы по кругу
        if !ANNOUNCED.swap(true, Ordering::Relaxed) || changed { let _ = slint::invoke_from_event_loop(done); }
    });
}

/// Теги этих файлов изменены, а дата файла прежняя: перечитать при следующей сверке.
pub fn invalidate(paths: &[PathBuf]) {
    let mut all = cached();
    for e in all.iter_mut().filter(|e| paths.contains(&e.path)) { e.modified = 0; }
    save(&all);
    *CACHE.lock().unwrap() = Some(all);
}

/// Путь -> (исполнитель, жанр) для правил умных плейлистов.
pub fn artists_genres() -> HashMap<PathBuf, (String, String)> {
    let found = auto::found();
    cached().into_iter().map(|e| {
        let genre = if e.genre.is_empty() { found.get(&e.path).cloned().unwrap_or_default() } else { e.genre };
        (e.path, (e.artist, genre))
    }).collect()
}

pub fn groups(view: &str) -> Vec<Group> {
    let kind = section(view);
    // ключ сортировки без учёта регистра и ключ, различающий альбомы
    let mut map: BTreeMap<(String, String), (String, String, Vec<Entry>)> = BTreeMap::new();
    let (found, level) = (auto::found(), auto::load().level);
    for e in cached() {
        let (name, owner) = match kind {
            "artists" => (e.artist.clone(), String::new()),
            "genres" => {
                let raw = if e.genre.is_empty() { found.get(&e.path).map_or("", String::as_str) } else { &e.genre };
                (genres::label(raw, level), String::new())
            }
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
