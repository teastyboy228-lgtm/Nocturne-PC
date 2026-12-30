//! Длительности треков (кэш в durations.txt): отсев коротких файлов и сводка по библиотеке.
use crate::{library, system, views::open_view, with};
use lofty::file::AudioFile;
use std::{collections::{BTreeMap, HashMap}, path::PathBuf, sync::atomic::{AtomicBool, Ordering}};

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Минимальная длина в секундах, 0 — показывать всё.
pub fn min_len() -> u64 { system::read("minlen.txt").and_then(|t| t.trim().parse().ok()).unwrap_or(0) }

pub fn cache() -> HashMap<PathBuf, u64> {
    system::read("durations.txt").unwrap_or_default().lines().filter_map(|l| {
        let (secs, path) = l.split_once('\t')?;
        Some((path.into(), secs.parse().ok()?))
    }).collect()
}

/// Ещё не измеренные треки остаются видимыми.
pub fn filter(items: &mut Vec<PathBuf>) {
    let min = min_len();
    if min == 0 { return; }
    let known = cache();
    items.retain(|p| known.get(p).is_none_or(|d| *d >= min));
}

pub fn set_min(secs: u64) {
    system::write("minlen.txt", secs.to_string());
    if secs > 0 { start(false); }
}

fn show(text: String) {
    let _ = slint::invoke_from_event_loop(move || with(|s| if let Some(w) = &s.window { w.set_lib_summary(text.into()); }));
}

fn summary(known: &HashMap<PathBuf, u64>) -> String {
    let tracks = library::tracks("all");
    let (mut secs, mut bytes, mut formats) = (0, 0, BTreeMap::<String, usize>::new());
    for p in &tracks {
        secs += known.get(p).copied().unwrap_or(0);
        bytes += p.metadata().map_or(0, |m| m.len());
        *formats.entry(p.extension().unwrap_or_default().to_string_lossy().to_uppercase()).or_default() += 1;
    }
    let formats: Vec<String> = formats.into_iter().map(|(f, n)| format!("{f} {n}")).collect();
    format!("Треков: {}\nОбщая длительность: {} ч {} мин\nЗанято на диске: {:.1} ГБ\nФорматы: {}\nСкрыто записей: {}",
        tracks.len(), secs / 3600, secs / 60 % 60, bytes as f64 / 1_073_741_824.0, formats.join(", "), crate::hidden::count())
}

/// Дочитывает неизвестные длительности в фоне; `report` — показать сводку.
pub fn start(report: bool) {
    if RUNNING.swap(true, Ordering::Relaxed) { return show("Подождите: файлы ещё читаются".into()); }
    std::thread::spawn(move || {
        let mut known = cache();
        let new: Vec<PathBuf> = library::tracks("all").into_iter().filter(|p| !known.contains_key(p)).collect();
        for (at, p) in new.iter().enumerate() {
            if at % 50 == 0 { show(format!("Читаю файлы: {at} из {}", new.len())); }
            if let Ok(file) = lofty::read_from_path(p) { known.insert(p.clone(), file.properties().duration().as_secs()); }
        }
        if !new.is_empty() {
            system::write("durations.txt", known.iter().map(|(p, d)| format!("{d}\t{}\n", p.display())).collect());
        }
        show(if report { summary(&known) } else { String::new() });
        RUNNING.store(false, Ordering::Relaxed);
        if !new.is_empty() {
            let _ = slint::invoke_from_event_loop(|| {
                let view = with(|s| { s.mixes.clear(); s.stale.clear(); s.view.clone() });
                open_view(view);
            });
        }
    });
}
