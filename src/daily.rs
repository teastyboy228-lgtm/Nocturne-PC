//! Микс дня и микс недели: состав сохраняется в файл и не меняется до конца срока.
use crate::{library, smart, system};
use std::{collections::{hash_map::DefaultHasher, HashMap, HashSet}, hash::{Hash, Hasher}, path::{Path, PathBuf}};

/// Что известно о треке при подборе.
pub struct Item { pub path: PathBuf, pub artist: String, pub liked: bool, pub disliked: bool, pub plays: u32, pub last: u64 }

fn mixed(mut v: Vec<&Item>, seed: u64) -> Vec<&Item> {
    v.sort_by_cached_key(|i| { let mut h = DefaultHasher::new(); (&i.path, seed).hash(&mut h); h.finish() });
    v
}

/// Микс дня: в основном любимое и часто слушаемое плюс новое у тех же исполнителей.
/// Микс недели: то, что не включали больше месяца или ни разу, сначала у знакомых исполнителей.
pub fn pick(items: &[Item], weekly: bool, seed: u64, now: u64) -> Vec<PathBuf> {
    let known = |i: &&Item| i.liked || i.plays > 0;
    let artists: HashSet<&str> = items.iter().filter(|i| !i.disliked).filter(known).map(|i| i.artist.as_str()).filter(|a| !a.is_empty()).collect();
    let pool = mixed(items.iter().filter(|i| !i.disliked).collect(), seed);
    let near = |i: &&Item| artists.contains(i.artist.as_str());
    let forgotten = |i: &&Item| i.last == 0 || now.saturating_sub(i.last) > 30 * 86400;
    let size = if weekly { 40 } else { 30 };
    let groups: Vec<(usize, Vec<&Item>)> = if weekly {
        vec![(size, pool.iter().copied().filter(forgotten).filter(near).collect()), (size, pool.iter().copied().filter(forgotten).collect())]
    } else {
        vec![(20, pool.iter().copied().filter(known).collect()), (10, pool.iter().copied().filter(|i| !known(i) && near(i)).collect())]
    };
    let mut out: Vec<&Item> = Vec::new();
    let mut taken: HashSet<&Path> = HashSet::new();
    // последним идёт всё остальное: в маленькой библиотеке микс не должен выйти пустым
    for (limit, group) in groups.into_iter().chain([(size, pool.clone())]) {
        let mut added = 0;
        for i in group {
            if out.len() >= size || added >= limit { break; }
            if taken.insert(&i.path) { out.push(i); added += 1; }
        }
    }
    mixed(out, seed ^ 0x9e37).into_iter().map(|i| i.path.clone()).collect()
}

/// Дни от 1970-01-01 по календарной дате.
fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

pub fn today() -> i64 {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        day_number(t.wYear.into(), t.wMonth.into(), t.wDay.into())
    }
    #[cfg(not(windows))]
    { (library::now() / 86400) as i64 }
}

/// Номер недели, новая начинается в понедельник (1970-01-01 был четвергом).
fn week(day: i64) -> i64 { (day + 3).div_euclid(7) }

pub fn items() -> Vec<Item> {
    let (stats, rated) = (library::stats(), smart::ratings());
    let favs: HashSet<PathBuf> = library::list("favorites.txt").into_iter().collect();
    let stars: &HashMap<PathBuf, u8> = &rated;
    library::tracks("all").into_iter().map(|path| {
        let artist = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.split_once(" - ")).map_or_else(String::new, |a| a.0.into());
        let rating = stars.get(&path).copied().unwrap_or(0);
        let (plays, last) = stats.get(&path).copied().unwrap_or_default();
        Item { liked: favs.contains(&path) || rating >= 4, disliked: (1..=2).contains(&rating), artist, plays, last, path }
    }).collect()
}

/// Треки микса по ключу "day" или "week".
pub fn tracks(kind: &str) -> Vec<PathBuf> {
    let weekly = kind == "week";
    let period = if weekly { week(today()) } else { today() };
    let file = if weekly { "weekmix.txt" } else { "daymix.txt" };
    let text = system::read(file).unwrap_or_default();
    let mut lines = text.lines();
    if lines.next() == Some(period.to_string().as_str()) {
        let saved: Vec<PathBuf> = lines.map(PathBuf::from).filter(|p| p.is_file()).collect();
        let mut saved = saved;
        crate::hidden::filter(&mut saved);
        if !saved.is_empty() { return saved; }
    }
    let out = pick(&items(), weekly, period as u64, library::now());
    if !out.is_empty() {
        system::write(file, format!("{period}\n{}", out.iter().map(|p| format!("{}\n", p.display())).collect::<String>()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: usize, liked: bool, disliked: bool, last: u64) -> Item {
        Item { path: format!("{n}.mp3").into(), artist: format!("a{}", n % 10), liked, disliked, plays: u32::from(last > 0), last }
    }

    #[test]
    fn periods() {
        assert_eq!(day_number(1970, 1, 1), 0);
        assert_eq!(day_number(2026, 12, 30), 20817);
        // понедельник 28.12.2026 начинает новую неделю
        assert_ne!(week(day_number(2026, 12, 27)), week(day_number(2026, 12, 28)));
        assert_eq!(week(day_number(2026, 12, 28)), week(day_number(2027, 1, 3)));
    }

    #[test]
    fn mixes() {
        let now = 100 * 86400;
        let all: Vec<Item> = (0..200).map(|n| item(n, n < 50, n >= 190, if n < 60 { now } else { 0 })).collect();
        let day = pick(&all, false, 1, now);
        assert_eq!(day.len(), 30);
        assert_eq!(day, pick(&all, false, 1, now));
        assert_ne!(day, pick(&all, false, 2, now));
        let week = pick(&all, true, 1, now);
        assert_eq!(week.len(), 40);
        for n in (0..60).chain(190..200) { assert!(!week.contains(&format!("{n}.mp3").into())); }
        assert_eq!(pick(&all[..5], true, 1, now).len(), 5);
    }
}
