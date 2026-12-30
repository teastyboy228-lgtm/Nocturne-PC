//! Переносит избранное, оценки, статистику и плейлисты вслед за переехавшими файлами.
use crate::{moved::{self, Print}, *};
use lofty::{config::ParseOptions, file::AudioFile, probe::Probe};
use std::{collections::HashMap, sync::atomic::{AtomicBool, Ordering}};

static RUNNING: AtomicBool = AtomicBool::new(false);
const FILES: [&str; 9] = ["favorites.txt", "history.txt", "ratings.txt", "stats.txt", "genres_found.txt", "session.txt", "daymix.txt", "weekmix.txt", "hidden.txt"];

fn status(text: String) {
    with(|s| if let Some(w) = &s.window { w.set_transfer_status(text.into()); });
}

fn load() -> HashMap<PathBuf, Print> {
    system::read("prints.txt").unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.splitn(3, '\t');
        let print = Print { size: p.next()?.parse().ok()?, ms: p.next()?.parse().ok()? };
        Some((PathBuf::from(p.next()?), print))
    }).collect()
}

fn save(all: &HashMap<PathBuf, Print>) {
    system::write("prints.txt", all.iter().map(|(p, v)| format!("{}\t{}\t{}\n", v.size, v.ms, p.display())).collect());
}

/// Отпечатки нынешних файлов; длительность читается только у новых и изменившихся.
fn scan(known: &HashMap<PathBuf, Print>) -> HashMap<PathBuf, Print> {
    let options = ParseOptions::new().read_cover_art(false).read_tags(false);
    library::tracks("all").into_iter().filter_map(|path| {
        let size = path.metadata().ok()?.len();
        let print = match known.get(&path) {
            Some(p) if p.size == size => *p,
            _ => Print { size, ms: Probe::open(&path).ok()?.options(options).read().ok()?.properties().duration().as_millis() as u64 },
        };
        Some((path, print))
    }).collect()
}

/// В фоне: запоминает отпечатки и переносит данные переехавших.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let known = load();
        let present = scan(&known);
        // отключённый диск — не переезд
        let gone: Vec<PathBuf> = known.keys().filter(|p| !p.exists() && p.ancestors().last().is_some_and(|d| d.exists())).cloned().collect();
        let found = moved::matches(&known, &gone, &present);
        // пропавшие без пары помним: файл может найтись позже
        let mut all = known;
        all.retain(|p, _| !found.contains_key(p));
        all.extend(present);
        let _ = slint::invoke_from_event_loop(move || {
            apply(&found);
            save(&all);
            RUNNING.store(false, Ordering::Relaxed);
            status(match found.len() {
                0 => "Переехавших треков не найдено".into(),
                n => format!("Перенесены данные переехавших треков: {n}"),
            });
        });
    });
}

fn apply(found: &HashMap<PathBuf, PathBuf>) {
    if found.is_empty() { return; }
    let map: HashMap<String, String> = found.iter().map(|(a, b)| (a.display().to_string(), b.display().to_string())).collect();
    let lists = library::playlists().into_iter().filter_map(|n| library::playlist_file(&n));
    for name in FILES.map(String::from).into_iter().chain(lists) {
        if let Some(text) = system::read(&name).and_then(|t| moved::rewrite(&t, &map)) { system::write(&name, text); }
    }
    for (old, new) in found {
        // найденный раньше текст переезжает вместе с треком
        let (from, to) = (lyrics::target(old), lyrics::target(new));
        if from.exists() && !to.exists() { let _ = std::fs::rename(from, to); }
    }
    with(|s| {
        s.favs = library::list("favorites.txt");
        for p in s.files.iter_mut() {
            if let Some(new) = found.get(p) { *p = new.clone(); }
        }
        s.mixes.clear();
        s.stale.clear();
    });
    log(&format!("переехало треков: {}", found.len()));
    let view = with(|s| s.view.clone());
    open_view(view);
    update();
}
