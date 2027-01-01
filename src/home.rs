//! Полки главной страницы. Ключи: t:файл, p:плейлист, a:папка|альбом, m:номер микса, d:day|week.
use crate::{library, system, tags};
use std::{collections::{hash_map::DefaultHasher, HashMap}, hash::{Hash, Hasher}, path::{Path, PathBuf}};

pub struct Mix { pub name: String, pub artists: String, pub tracks: Vec<PathBuf>, pub cover: PathBuf }

fn keys(file: &str) -> Vec<String> { system::read(file).unwrap_or_default().lines().map(String::from).collect() }
fn put(file: &str, v: &[String]) { system::write(file, v.join("\n")); }

pub fn pins() -> Vec<String> { keys("pins.txt") }

pub fn toggle_pin(key: &str) {
    let mut p = pins();
    if p.iter().any(|k| k == key) { p.retain(|k| k != key) } else { p.insert(0, key.into()) }
    put("pins.txt", &p);
}

/// Счётчики запусков из блоков главной (по номеру блока).
pub fn usage() -> [u32; 4] {
    let mut out = [0; 4];
    for (to, from) in out.iter_mut().zip(keys("homeuse.txt")) { *to = from.parse().unwrap_or(0); }
    out
}

pub fn used(id: usize) {
    let mut u = usage();
    if let Some(n) = u.get_mut(id) { *n = n.saturating_add(1); }
    put("homeuse.txt", &u.map(|n| n.to_string()));
}

pub fn touch(key: String) {
    let mut r = keys("recent.txt");
    r.retain(|k| *k != key);
    r.insert(0, key);
    r.truncate(30);
    put("recent.txt", &r);
}

/// «Послушать снова»: недавнее без закреплённого, до 15.
pub fn again() -> Vec<String> {
    let pinned = pins();
    let mut out: Vec<String> = Vec::new();
    let history = library::list("history.txt").into_iter().map(|p| format!("t:{}", p.display()));
    for k in keys("recent.txt").into_iter().chain(history) {
        if out.len() >= 15 { break; }
        if !out.contains(&k) && !pinned.contains(&k) { out.push(k); }
    }
    out
}

pub fn album_key(path: &Path) -> Option<String> {
    let album = tags::fields(path)[2].clone();
    (!album.is_empty()).then(|| format!("a:{}|{album}", path.parent().unwrap_or(path).display()))
}

pub fn tracks(key: &str) -> Vec<PathBuf> {
    let Some((kind, rest)) = key.split_once(':') else { return Vec::new() };
    match kind {
        "t" => Some(PathBuf::from(rest)).filter(|p| p.is_file()).into_iter().collect(),
        "p" => library::tracks(rest),
        "d" => crate::daily::tracks(rest),
        "a" => rest.split_once('|').map_or_else(Vec::new, |(dir, album)| {
            library::tracks(&format!("dir:{dir}")).into_iter().filter(|p| tags::fields(p)[2] == album).collect()
        }),
        _ => Vec::new(),
    }
}

fn shuffled(mut v: Vec<PathBuf>, seed: u64) -> Vec<PathBuf> {
    v.sort_by_cached_key(|p| { let mut h = DefaultHasher::new(); (p, seed).hash(&mut h); h.finish() });
    v
}

/// Миксы по исполнителям (из имени файла «Исполнитель - Название»), любимые первыми.
pub fn mixes(favs: &[PathBuf]) -> Vec<Mix> {
    let mut all = library::tracks("all");
    if all.is_empty() { all = library::tracks("history"); }
    let stats = library::stats();
    let seed = library::now();
    let mut by: HashMap<String, (u32, Vec<PathBuf>)> = HashMap::new();
    for p in all {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let Some((artist, _)) = stem.split_once(" - ") else { continue };
        let e = by.entry(artist.into()).or_default();
        e.0 += 1 + stats.get(&p).map_or(0, |v| v.0 * 5) + if favs.contains(&p) { 15 } else { 0 };
        e.1.push(p);
    }
    let mut ranked: Vec<_> = by.into_iter().collect();
    ranked.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
    let make = |name: String, picks: Vec<&(String, (u32, Vec<PathBuf>))>| {
        let artists = picks.iter().take(4).map(|a| a.0.as_str()).collect::<Vec<_>>().join(", ");
        let mut tracks = shuffled(picks.iter().flat_map(|a| a.1 .1.clone()).collect(), seed);
        tracks.truncate(40);
        // обложка от разных исполнителей, чтобы карточки не повторялись
        let cover = picks.first().and_then(|a| a.1 .1.first()).cloned().unwrap_or_default();
        Mix { name, artists, tracks, cover }
    };
    let mut out: Vec<Mix> = (0..10).filter(|&i| i < ranked.len())
        .map(|i| make(format!("Мой микс {}", i + 1), ranked.iter().skip(i).step_by(10).take(8).collect())).collect();
    if !ranked.is_empty() {
        let mut all = make("Мой супермикс".into(), ranked.iter().take(20).collect());
        if let Some(p) = ranked.get(10).and_then(|a| a.1 .1.first()) { all.cover = p.clone(); }
        out.insert(0, all);
    }
    out
}
