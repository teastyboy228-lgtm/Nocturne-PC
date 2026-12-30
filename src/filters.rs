//! Фильтры библиотеки. Выбор записан в ключе экрана: "filter:формат,длина,добавлен,прослушивания,теги".
use crate::{index, library, scan};
use std::time::Duration;

const LABELS: [&[&str]; 5] = [
    &["Формат: любой", "MP3", "FLAC", "M4A", "OGG", "WAV"],
    &["Длина: любая", "До 3 мин", "3–6 мин", "Дольше 6 мин"],
    &["Добавлены: когда угодно", "За сутки", "За неделю", "За месяц", "За год"],
    &["Прослушивания: любые", "Не слушали", "1–4 раза", "От 5 раз"],
    &["Теги: все", "Без тегов"],
];

fn parse(key: &str) -> [usize; 5] {
    let mut v = [0; 5];
    for (i, n) in key.strip_prefix("filter:").unwrap_or_default().split(',').take(5).enumerate() {
        v[i] = n.parse().ok().filter(|n| *n < LABELS[i].len()).unwrap_or(0);
    }
    v
}

pub fn labels(key: &str) -> [&'static str; 5] {
    let v = parse(key);
    std::array::from_fn(|i| LABELS[i][v[i]])
}

/// Ключ после нажатия на фильтр `field`; всё остальное сбрасывает фильтры.
pub fn next(key: &str, field: &str) -> String {
    let mut v = parse(key);
    match field.parse::<usize>() {
        Ok(i) if i < 5 => v[i] = (v[i] + 1) % LABELS[i].len(),
        _ => v = [0; 5],
    }
    if v == [0; 5] { "all".into() } else { format!("filter:{}", v.map(|n| n.to_string()).join(",")) }
}

pub fn needs_tags(key: &str) -> bool { parse(key)[4] == 1 }

pub fn needs_durations(key: &str) -> bool { parse(key)[1] != 0 }

pub fn tracks(key: &str) -> Vec<std::path::PathBuf> {
    let [format, length, added, plays, tags] = parse(key);
    let mut items = library::tracks("all");
    if format > 0 {
        items.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(LABELS[0][format])));
    }
    if length > 0 {
        let known = scan::cache();
        items.retain(|p| known.get(p).is_some_and(|&d| match length { 1 => d < 180, 2 => (180..=360).contains(&d), _ => d > 360 }));
    }
    if added > 0 {
        let span = Duration::from_secs(86400 * [1, 7, 30, 365][added - 1]);
        items.retain(|p| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age <= span)));
    }
    if plays > 0 {
        let stats = library::stats();
        items.retain(|p| { let n = stats.get(p).map_or(0, |s| s.0); match plays { 1 => n == 0, 2 => (1..5).contains(&n), _ => n >= 5 } });
    }
    if tags > 0 {
        let bare = index::untagged();
        items.retain(|p| bare.contains(p));
    }
    items
}
