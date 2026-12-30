//! Фоновый поиск: жанры для треков без жанра и тексты для играющего. Музыкальные файлы не меняются.
use crate::*;
use lofty::{config::ParseOptions, file::{AudioFile, TaggedFileExt}, probe::Probe, tag::Accessor};
use std::{cell::RefCell, collections::HashMap, sync::atomic::{AtomicBool, Ordering}};

#[derive(Clone, Copy)]
pub struct Auto { pub genres: bool, pub lyrics: bool, pub level: u8 }

static RUNNING: AtomicBool = AtomicBool::new(false);
thread_local! { static ASKED: RefCell<Option<PathBuf>> = RefCell::default(); }

pub fn load() -> Auto {
    let text = system::read("auto.txt").unwrap_or_default();
    let mut v = text.split_whitespace().map(|x| x.parse::<u8>().unwrap_or(0));
    Auto { genres: v.next() == Some(1), lyrics: v.next() == Some(1), level: v.next().unwrap_or(1).min(2) }
}

fn save(a: Auto) { system::write("auto.txt", format!("{} {} {}", a.genres as u8, a.lyrics as u8, a.level)); }

/// Путь -> найденный жанр; пустая строка: искали и не нашли.
pub fn found() -> HashMap<PathBuf, String> {
    system::read("genres_found.txt").unwrap_or_default().lines()
        .filter_map(|l| l.split_once('\t')).map(|(g, p)| (p.into(), g.into())).collect()
}

fn status(text: String) {
    let _ = slint::invoke_from_event_loop(move || with(|s| if let Some(w) = &s.window { w.set_auto_status(text.into()); }));
}

pub fn set(what: slint::SharedString, value: i32) {
    let mut a = load();
    match what.as_str() {
        "genres" => a.genres = value == 1,
        "lyrics" => a.lyrics = value == 1,
        _ => a.level = value.clamp(0, 2) as u8,
    }
    save(a);
    ASKED.with_borrow_mut(|p| *p = None);
    start();
    show();
    let view = with(|s| s.view.clone());
    if what == "level" && index::section(&view) == "genres" { open_view("genres".into()); }
}

pub fn show() {
    let a = load();
    with(|s| if let Some(w) = &s.window {
        w.set_auto_genres(a.genres);
        w.set_auto_lyrics(a.lyrics);
        w.set_genre_level(a.level as i32);
    });
}

/// Запускает поиск жанров, если он включён и ещё не идёт.
pub fn start() {
    if !load().genres || RUNNING.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        status(search());
        RUNNING.store(false, Ordering::Relaxed);
    });
}

fn search() -> String {
    let mut known = found();
    let paths = library::tracks("all");
    let (mut errors, mut added) = (0, 0);
    let options = ParseOptions::new().read_cover_art(false);
    for (at, path) in paths.iter().enumerate() {
        if !load().genres { return format!("Поиск жанров выключен. Найдено: {added}"); }
        if known.contains_key(path) { continue; }
        let Some(file) = Probe::open(path).ok().and_then(|p| p.options(options).read().ok()) else { continue };
        let tag = file.primary_tag().or_else(|| file.first_tag());
        if tag.and_then(|t| t.genre()).is_some_and(|g| !g.trim().is_empty()) { continue; }
        let stem = stem(path).to_string();
        let name = stem.split_once(" - ");
        let artist = tag.and_then(|t| t.artist()).map(|v| v.to_string()).filter(|v| !v.is_empty()).or_else(|| name.map(|n| n.0.into()));
        let title = tag.and_then(|t| t.title()).map(|v| v.to_string()).filter(|v| !v.is_empty()).or_else(|| name.map(|n| n.1.into()));
        let (Some(artist), Some(title)) = (artist, title) else { continue };
        status(format!("Ищу жанры: {} из {}, найдено {added}", at + 1, paths.len()));
        // iTunes принимает около 20 запросов в минуту
        std::thread::sleep(Duration::from_millis(3500));
        match online::find_details(&artist, &title, file.properties().duration().as_secs_f64()) {
            Ok(result) => {
                errors = 0;
                let genre = result.map(|d| d.genre.replace(['\t', '\n', '\r'], " ")).unwrap_or_default();
                added += !genre.is_empty() as usize;
                known.insert(path.clone(), genre);
                system::write("genres_found.txt", known.iter().map(|(p, g)| format!("{g}\t{}\n", p.display())).collect());
            }
            Err(e) => {
                log(&format!("фоновый поиск: {e}"));
                errors += 1;
                if errors == 3 { return "Сервер не отвечает, поиск продолжится после перезапуска".into(); }
            }
        }
    }
    format!("Жанры проверены, найдено новых: {added}")
}

/// Ищет текст для играющего трека, один раз за проигрывание.
pub fn lyrics_tick() {
    let job = with(|s| {
        if !is_playing(s) || s.total.is_zero() || s.info.artist.is_empty() { return None; }
        let path = s.files.get(s.index)?;
        if ASKED.with_borrow(|p| p.as_ref() == Some(path)) { return None; }
        ASKED.with_borrow_mut(|p| *p = Some(path.clone()));
        Some((path.clone(), s.info.artist.clone(), s.info.title.clone(), s.total.as_secs_f64()))
    });
    let Some((path, artist, title, seconds)) = job else { return };
    if !load().lyrics || path.with_extension("lrc").exists() || lyrics::target(&path).exists() || !lyrics::load(&path).is_empty() { return; }
    std::thread::spawn(move || {
        let Ok(text) = online::synced_lyrics(&artist, &title, seconds) else { return };
        let _ = slint::invoke_from_event_loop(move || {
            // пока искали, файл мог появиться
            if lyrics::target(&path).exists() || std::fs::write(lyrics::target(&path), text).is_err() { return; }
            with(|s| s.lyrics_of = None);
            update();
        });
    });
}
