//! Главная: «Миксы треков» и микс одного исполнителя. Состав меняется раз в сутки.
use crate::{daily, library, views, Card, Main};
use std::{cell::RefCell, collections::BTreeMap, path::PathBuf};

#[derive(Default)]
struct Picked { day: i64, mix: Vec<PathBuf>, name: String, artist: Vec<PathBuf> }

thread_local!(static PICKED: RefCell<Picked> = Default::default());

pub fn mix() -> Vec<PathBuf> { PICKED.with_borrow(|p| p.mix.clone()) }
pub fn artist() -> Vec<PathBuf> { PICKED.with_borrow(|p| p.artist.clone()) }

/// Исполнитель дня — из тех, у кого не меньше восьми треков.
fn choose_artist(day: i64) -> (String, Vec<PathBuf>) {
    let mut by: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for p in library::tracks("all") {
        let Some(name) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.split_once(" - ")).map(|a| a.0.to_string()) else { continue };
        by.entry(name).or_default().push(p);
    }
    by.retain(|_, v| v.len() >= 8);
    let count = by.len();
    let Some((name, mut tracks)) = by.into_iter().nth(day.unsigned_abs() as usize % count.max(1)) else { return Default::default() };
    tracks.truncate(30);
    (name, tracks)
}

pub fn show(w: &Main) {
    let day = daily::today();
    PICKED.with_borrow_mut(|p| {
        if p.day != day || p.mix.is_empty() || p.mix.iter().chain(&p.artist).any(|f| !f.is_file()) {
            // своё зерно, чтобы список не повторял «Микс дня»
            p.mix = daily::pick(&daily::items(), false, day as u64 * 31 + 7, library::now());
            (p.name, p.artist) = choose_artist(day);
            p.day = day;
        }
        w.set_tmix_count(p.mix.len() as i32);
        w.set_artist_title(if p.artist.is_empty() { Default::default() } else { format!("Исполнитель: {}", p.name).into() });
        w.set_artist_cards(views::model(p.artist.iter().enumerate().map(|(i, f)| {
            let stem = f.file_stem().unwrap_or_default().to_string_lossy();
            let title = stem.split_once(" - ").map_or(stem.as_ref(), |a| a.1);
            Card { name: title.into(), sub: p.name.as_str().into(), cover: views::cached_cover(f), key: i.to_string().into(), badge: Default::default() }
        }).collect()));
    });
}
