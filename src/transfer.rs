//! Резервная копия настроек ПК и перенос данных с телефона.
use crate::*;
use lofty::{config::ParseOptions, file::{AudioFile, TaggedFileExt}, probe::Probe, tag::Accessor};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const FORMAT: &str = "nocturne-pc-backup";
// кэш тегов и страховочная копия в бэкап не входят
const SKIP: [&str; 3] = ["index.txt", "edges.txt", "before-restore.json"];

fn status(text: &str) {
    with(|s| if let Some(w) = &s.window { w.set_transfer_status(text.into()); });
}

/// Все настройки: имя относительно папки Nocturne -> содержимое.
fn collect() -> Result<String, String> {
    let root = system::file("").ok_or("нет папки настроек")?;
    let mut files = Map::new();
    for sub in ["", "playlists", "smart"] {
        for entry in std::fs::read_dir(root.join(sub)).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry.path().is_file() || SKIP.contains(&name.as_str()) { continue; }
            let text = std::fs::read_to_string(entry.path()).map_err(|e| format!("{name}: {e}"))?;
            files.insert(if sub.is_empty() { name } else { format!("{sub}/{name}") }, text.into());
        }
    }
    Ok(json!({ "format": FORMAT, "files": files }).to_string())
}

/// Только простые имена в своей папке и двух подпапках.
fn safe(name: &str) -> bool {
    let file = name.strip_prefix("playlists/").or_else(|| name.strip_prefix("smart/")).unwrap_or(name);
    !file.is_empty() && !file.contains(['/', '\\', ':']) && file != ".." && !SKIP.contains(&name)
}

pub fn save() {
    let Some(path) = rfd::FileDialog::new().set_file_name("nocturne-pc-backup.json").add_filter("Копия Nocturne", &["json"]).save_file() else { return };
    with(|s| save_session(s));
    let result = collect().and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
    status(&match result { Ok(()) => "Копия сохранена".into(), Err(e) => format!("Не сохранено: {e}") });
}

/// Принимает и копию ПК, и копию с телефона.
pub fn load() {
    let Some(path) = rfd::FileDialog::new().add_filter("Копия Nocturne", &["json"]).pick_file() else { return };
    let root: Option<Value> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok());
    let Some(root) = root else { return status("Файл не читается") };
    if root["format"] == FORMAT { return restore(&root); }
    let Some(phone) = phone::parse(&root) else { return status("Это не копия Nocturne") };
    status("Сопоставляю треки…");
    std::thread::spawn(move || {
        let files = local();
        let found = phone::matches(&phone.tracks, &files);
        let _ = slint::invoke_from_event_loop(move || import(phone, found));
    });
}

fn restore(root: &Value) {
    let Some(files) = root["files"].as_object() else { return status("Копия повреждена") };
    // сначала сохраняем то, что есть, на случай ошибочного выбора файла
    match (collect(), system::file("before-restore.json")) {
        (Ok(now), Some(path)) if std::fs::write(&path, &now).is_ok() => {}
        _ => return status("Не удалось сохранить текущие настройки, восстановление отменено"),
    }
    for (name, text) in files {
        if let (true, Some(text)) = (safe(name), text.as_str()) { system::write(name, text.into()); }
    }
    with(|s| {
        s.volume = system::load_volume();
        s.sound = fx::load();
        s.opt = system::load_options();
        s.favs = library::list("favorites.txt");
        (s.shuffle, s.repeat) = system::load_mode();
        reorder(s);
        s.mixes.clear();
        s.stale.clear();
        let Some(w) = &s.window else { return };
        let (mode, pick, _) = system::load_look();
        w.global::<Th>().set_mode(mode);
        w.global::<Th>().set_pick(pick);
        show_sidebar(w);
    });
    open_view("home".into());
    status("Восстановлено. Прежние настройки: before-restore.json в папке %APPDATA%\\Nocturne");
    update();
}

/// Теги и длительность всех треков библиотеки.
fn local() -> Vec<phone::Local> {
    library::tracks("all").into_iter().filter_map(|path| {
        let size = path.metadata().ok()?.len();
        let file = Probe::open(&path).ok()?.options(ParseOptions::new().read_cover_art(false)).read().ok()?;
        let tag = file.primary_tag().or_else(|| file.first_tag());
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        let title = tag.and_then(|t| t.title()).map(|v| v.into_owned()).filter(|v| !v.is_empty()).unwrap_or(stem);
        let artist = tag.and_then(|t| t.artist()).map(|v| v.into_owned()).unwrap_or_default();
        Some(phone::Local { ms: file.properties().duration().as_millis() as u64, size, title, artist, path })
    }).collect()
}

/// Добавляет к тому, что есть на ПК, ничего не удаляя. Повторный импорт ничего не удваивает.
fn import(phone: phone::Phone, found: HashMap<i64, PathBuf>) {
    let favorites = with(|s| {
        let mut added = 0;
        for p in phone.favorites.iter().filter_map(|id| found.get(id)) {
            if !s.favs.contains(p) { s.favs.push(p.clone()); added += 1; }
        }
        library::save("favorites.txt", &s.favs);
        added
    });

    let rated = smart::ratings();
    let mut ratings = 0;
    for (id, &stars) in &phone.ratings {
        if let Some(p) = found.get(id).filter(|p| !rated.contains_key(*p)) { smart::rate(p, stars); ratings += 1; }
    }

    let mut stats = library::stats();
    for (id, &plays) in &phone.counts {
        let Some(p) = found.get(id) else { continue };
        let e = stats.entry(p.clone()).or_default();
        *e = (e.0.max(plays), e.1.max(phone.last.get(id).copied().unwrap_or(0)));
    }
    system::write("stats.txt", stats.iter().map(|(p, (n, at))| format!("{n}\t{at}\t{}\n", p.display())).collect());

    let mut lists = 0;
    for (name, ids) in &phone.playlists {
        let Some(file) = library::playlist_file(name) else { continue };
        let mut items = library::list(&file);
        for p in ids.iter().filter_map(|id| found.get(id)) {
            if !items.contains(p) { items.push(p.clone()); }
        }
        if !items.is_empty() { library::save(&file, &items); lists += 1; }
    }

    with(|s| {
        s.mixes.clear();
        s.stale.clear();
        if let Some(w) = &s.window { show_sidebar(w); }
    });
    let view = with(|s| s.view.clone());
    open_view(view);
    status(&format!("Найдено треков: {} из {}. В избранное добавлено: {favorites}, оценок: {ratings}, плейлистов: {lists}",
        found.len(), phone.tracks.len()));
    update();
}
