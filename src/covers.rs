//! Недостающие обложки из интернета. Складываются в кэш плеера, музыкальные файлы не меняются.
use crate::{library, online, system, tags, with};
use lofty::file::TaggedFileExt;
use std::{collections::HashSet, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering}};

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

/// Файл кэша для пары «исполнитель, альбом» (FNV-1a: имя не меняется между сборками).
pub fn cached(artist: &str, album: &str) -> Option<PathBuf> {
    if album.trim().is_empty() { return None; }
    let key = format!("{}\t{}", artist.trim().to_lowercase(), album.trim().to_lowercase());
    let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    system::file("covers").map(|d| d.join(format!("{hash:016x}.jpg")))
}

fn embedded(path: &Path) -> bool {
    lofty::read_from_path(path).is_ok_and(|f| f.primary_tag().or_else(|| f.first_tag()).is_some_and(|t| !t.pictures().is_empty()))
}

fn status(text: String) {
    let _ = slint::invoke_from_event_loop(move || with(|s| if let Some(w) = &s.window { w.set_lib_summary(text.into()); }));
}

/// Запускает загрузку для всей библиотеки; повторное нажатие останавливает.
pub fn all() {
    if RUNNING.swap(true, Ordering::Relaxed) { return STOP.store(true, Ordering::Relaxed); }
    STOP.store(false, Ordering::Relaxed);
    std::thread::spawn(|| {
        let tracks = library::tracks("all");
        let (mut seen, mut saved) = (HashSet::new(), 0);
        for (at, path) in tracks.iter().enumerate() {
            if STOP.load(Ordering::Relaxed) { break; }
            let [title, artist, album] = tags::fields(path);
            let Some(file) = cached(&artist, &album) else { continue };
            if !seen.insert(file.clone()) || file.is_file() || embedded(path) { continue; }
            status(format!("Обложки: {} из {}, найдено {saved}. Нажмите кнопку ещё раз, чтобы остановить", at + 1, tracks.len()));
            if let Some(data) = online::find_cover(&artist, &title, &album, tags::seconds(path) as f64) {
                if file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&file, data).is_ok() { saved += 1; }
            }
        }
        status(format!("Загружено обложек: {saved}"));
        RUNNING.store(false, Ordering::Relaxed);
    });
}
