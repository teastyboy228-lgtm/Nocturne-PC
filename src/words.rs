//! Тексты: выбор источников, поиск для всей библиотеки и ручная вставка.
use crate::*;
use std::{cell::RefCell, sync::atomic::{AtomicBool, Ordering}};

pub const SOURCES: [&str; 5] = ["LRCLIB", "Unison", "lrc.red", "KuGou", "NetEase"];
pub const NOT_FOUND: &str = "Синхронный текст не найден";

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
// трек, для которого открыта вставка: смена трека окно не уводит
thread_local! { static EDITING: RefCell<Option<PathBuf>> = RefCell::default(); }

/// Какие источники включены, в порядке SOURCES. В файле лежат выключенные.
pub fn enabled() -> [bool; 5] {
    let off = system::read("sources_off.txt").unwrap_or_default();
    SOURCES.map(|n| !off.lines().any(|l| l == n))
}

pub fn show(w: &Main) {
    let on = enabled();
    w.set_sources(model(SOURCES.iter().zip(on).map(|(n, on)| Pick { name: (*n).into(), note: "".into(), on }).collect()));
}

pub fn toggle(index: i32) {
    let mut on = enabled();
    let Some(v) = on.get_mut(index as usize) else { return };
    *v = !*v;
    system::write("sources_off.txt", SOURCES.iter().zip(on).filter(|v| !v.1).map(|v| *v.0).collect::<Vec<_>>().join("\n"));
    with(|s| if let Some(w) = &s.window { show(w); });
}

fn status(text: String, running: bool) {
    let _ = slint::invoke_from_event_loop(move || with(|s| if let Some(w) = &s.window {
        w.set_bulk_lyrics_status(text.into());
        w.set_bulk_lyrics_running(running);
    }));
}

/// Запускает или останавливает поиск по всей библиотеке.
pub fn all() {
    if RUNNING.swap(true, Ordering::Relaxed) { return STOP.store(true, Ordering::Relaxed); }
    STOP.store(false, Ordering::Relaxed);
    status("Готовлю список…".into(), true);
    std::thread::spawn(|| {
        status(search(), false);
        RUNNING.store(false, Ordering::Relaxed);
    });
}

fn search() -> String {
    let paths = library::tracks("all");
    let (mut saved, mut errors) = (0, 0);
    for (at, path) in paths.iter().enumerate() {
        if STOP.load(Ordering::Relaxed) { return format!("Остановлено. Сохранено текстов: {saved}"); }
        let target = lyrics::target(path);
        if path.with_extension("lrc").exists() || target.exists() || lyrics::load(path).iter().any(|l| l.at.is_some()) { continue; }
        let info = tags::read(path);
        if info.artist.is_empty() { continue; }
        let seconds = tags::seconds(path);
        if seconds == 0 { continue; }
        status(format!("Ищу: {} из {}, сохранено {saved}", at + 1, paths.len()), true);
        match online::synced_lyrics(&info.artist, &info.title, seconds as f64) {
            Ok(text) => {
                errors = 0;
                // пока искали, файл мог появиться
                if !target.exists() && std::fs::write(&target, text).is_ok() { saved += 1; }
            }
            Err(e) if e == NOT_FOUND => errors = 0,
            Err(e) => {
                log(&format!("тексты: {e}"));
                errors += 1;
                if errors == 3 { return format!("Нет связи с источниками. Сохранено текстов: {saved}"); }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = slint::invoke_from_event_loop(|| { with(|s| s.lyrics_of = None); update(); });
    format!("Готово. Сохранено текстов: {saved}")
}

pub fn manual(what: slint::SharedString, text: slint::SharedString) {
    match what.as_str() {
        "open" => with(|s| {
            let Some(path) = s.files.get(s.index).cloned() else { return };
            if let Some(w) = &s.window {
                w.set_paste_title(stem(&path));
                w.set_paste_text("".into());
                w.set_paste_open(true);
            }
            EDITING.with_borrow_mut(|e| *e = Some(path));
        }),
        "web" => {
            let Some(path) = EDITING.with_borrow(Clone::clone) else { return };
            let info = tags::read(&path);
            system::browse(&format!("https://duckduckgo.com/?q={}", matching::encode(&format!("{} {} текст песни", info.artist, info.title))));
        }
        "save" => {
            let Some(path) = EDITING.with_borrow(Clone::clone) else { return };
            let text = matching::clean_lyrics(&text);
            if text.is_empty() { return; }
            let target = lyrics::target(&path);
            // прежний текст не теряем
            if target.exists() { let _ = std::fs::rename(&target, target.with_extension("lrc.bak")); }
            let result = std::fs::write(&target, text);
            with(|s| {
                s.lyrics_of = None;
                if let Some(w) = &s.window {
                    w.set_paste_open(false);
                    if let Err(e) = result { w.set_lyric_status(format!("Не удалось сохранить: {e}").into()); }
                }
            });
            update();
        }
        _ => with(|s| if let Some(w) = &s.window { w.set_paste_open(false); }),
    }
}
