//! Громкость треков без тегов ReplayGain: замеры в фоне и их кэш.
use crate::{measure, *};
use std::{collections::{HashMap, HashSet}, sync::{Mutex, atomic::{AtomicBool, Ordering}}};

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
type Cache = HashMap<PathBuf, (u64, f32)>; // размер файла и усиление
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static BUSY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn size(path: &Path) -> u64 { path.metadata().map_or(0, |m| m.len()) }

fn cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    f(CACHE.lock().unwrap().get_or_insert_with(|| {
        system::read("loudness.txt").unwrap_or_default().lines().filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            let value = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            Some((PathBuf::from(p.next()?), value))
        }).collect()
    }))
}

/// Уже измеренное усиление; 1.0 у тех, что измерить не удалось.
pub fn get(path: &Path) -> Option<f32> {
    let now = size(path);
    cache(|c| c.get(path).filter(|v| v.0 == now).map(|v| v.1))
}

fn run(path: &Path) {
    let value = (size(path), measure::file(path).unwrap_or(1.0));
    cache(|c| {
        c.insert(path.into(), value);
        system::write("loudness.txt", c.iter().map(|(p, (s, g))| format!("{s}\t{g}\t{}\n", p.display())).collect());
    });
}

/// Есть тег или замер — делать нечего.
fn known(path: &Path) -> bool { get(path).is_some() || fx::replay_gain(path).is_some() }

/// Замеряет один файл в фоне.
pub fn request(path: &Path) {
    if get(path).is_some() || !BUSY.lock().unwrap().get_or_insert_default().insert(path.into()) { return; }
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        if !known(&path) { run(&path); }
        // тегированные остаются в списке, чтобы не читать их каждые полсекунды
        if get(&path).is_some() { BUSY.lock().unwrap().get_or_insert_default().remove(&path); }
    });
}

fn status(text: String, running: bool) {
    let _ = slint::invoke_from_event_loop(move || with(|s| if let Some(w) = &s.window {
        w.set_loudness_status(text.into());
        w.set_loudness_running(running);
    }));
}

/// Запускает или останавливает замер всей библиотеки.
pub fn all() {
    if RUNNING.swap(true, Ordering::Relaxed) { return STOP.store(true, Ordering::Relaxed); }
    STOP.store(false, Ordering::Relaxed);
    status("Готовлю список…".into(), true);
    std::thread::spawn(|| {
        let paths = library::tracks("all");
        let mut done = 0;
        let mut message = None;
        for (at, path) in paths.iter().enumerate() {
            if STOP.load(Ordering::Relaxed) { message = Some(format!("Остановлено. Измерено: {done}")); break; }
            if known(path) { continue; }
            status(format!("Измеряю: {} из {}", at + 1, paths.len()), true);
            run(path);
            done += 1;
        }
        status(message.unwrap_or_else(|| format!("Готово. Измерено новых: {done}")), false);
        RUNNING.store(false, Ordering::Relaxed);
    });
}
