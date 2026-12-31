//! Резервная копия настроек ПК и перенос данных с телефона.
use crate::*;
use lofty::{config::ParseOptions, file::{AudioFile, TaggedFileExt}, probe::Probe, tag::Accessor};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const FORMAT: &str = "nocturne-pc-backup";
// кэш тегов и страховочная копия в бэкап не входят
const SKIP: [&str; 7] = ["durations.txt", "index.txt", "edges.txt", "prints.txt", "before-restore.json", "autobackup.txt", "loudness.txt"];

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

/// Как часто (в днях, 0 — выключено), когда делали последний раз и куда.
fn schedule() -> (u64, u64, PathBuf) {
    let text = system::read("autobackup.txt").unwrap_or_default();
    let mut p = text.splitn(3, '\t');
    let days = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let last = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    (days, last, p.next().unwrap_or_default().into())
}

fn keep(days: u64, last: u64, folder: &Path) {
    system::write("autobackup.txt", format!("{days}\t{last}\t{}", folder.display()));
}

pub fn show_schedule(w: &Main) {
    let (days, _, folder) = schedule();
    w.set_backup_days(days as i32);
    w.set_backup_folder(folder.display().to_string().into());
}

pub fn set_schedule(days: i32) {
    let (_, _, mut folder) = schedule();
    // -1 — сменить папку
    if days < 0 || (days > 0 && folder.as_os_str().is_empty()) {
        let Some(chosen) = rfd::FileDialog::new().pick_folder() else { return };
        folder = chosen;
    }
    let days = if days < 0 { schedule().0 } else { days as u64 };
    keep(days, 0, &folder);
    with(|s| if let Some(w) = &s.window { show_schedule(w); });
    run_if_due();
}

/// Делает очередную копию, если подошёл срок; хранит пять последних.
fn run_if_due() {
    let (days, last, folder) = schedule();
    let now = library::now();
    if days == 0 || now.saturating_sub(last) < days * 86_400 { return; }
    with(|s| save_session(s));
    let path = folder.join(format!("nocturne-auto-{}.json", m3u::date(now)));
    match collect().and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string())) {
        Ok(()) => {
            keep(days, now, &folder);
            let mut old: Vec<PathBuf> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("nocturne-auto-") && n.ends_with(".json")))
                .collect();
            old.sort();
            for p in old.iter().rev().skip(5) { let _ = std::fs::remove_file(p); }
            status(&format!("Автокопия сохранена: {}", path.display()));
        }
        Err(e) => {
            log(&format!("автокопия: {e}"));
            status(&format!("Автокопия не сохранена: {e}"));
        }
    }
}

/// Проверяет срок при запуске и дальше раз в час.
pub fn start_schedule() {
    std::thread::spawn(|| loop {
        if slint::invoke_from_event_loop(run_if_due).is_err() { return; }
        std::thread::sleep(Duration::from_secs(3600));
    });
}

pub fn export_playlist() {
    let (view, items) = with(|s| (s.view.clone(), library::list(&s.view)));
    if !view.starts_with("playlists/") { return; }
    let name = Path::new(&view).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Some(path) = rfd::FileDialog::new().set_file_name(format!("{name}.m3u8")).add_filter("Плейлист", &["m3u8"]).save_file() else { return };
    let text = m3u::write(&items, path.parent().unwrap_or(Path::new("")));
    if let Err(e) = std::fs::write(&path, text) {
        rfd::MessageDialog::new().set_title("Nocturne").set_description(format!("Не сохранено: {e}")).show();
    }
}

pub fn import_playlist() {
    let Some(path) = rfd::FileDialog::new().add_filter("Плейлист", &["m3u", "m3u8"]).pick_file() else { return };
    let Ok(bytes) = std::fs::read(&path) else { return status("Файл не читается") };
    let wanted = m3u::parse(&m3u::decode(&bytes), path.parent().unwrap_or(Path::new("")));
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Some(file) = library::playlist_file(&name) else { return status("Неподходящее имя файла") };
    // чего нет по указанному пути, ищем в библиотеке по имени файла
    let mut by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let key = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    for p in library::tracks("all") { by_name.entry(key(&p)).or_default().push(p); }
    let mut items = library::list(&file);
    let mut found = 0;
    for p in &wanted {
        let hit = if p.is_file() { Some(p.clone()) } else { by_name.get(&key(p)).filter(|v| v.len() == 1).map(|v| v[0].clone()) };
        let Some(hit) = hit else { continue };
        found += 1;
        if !items.contains(&hit) { items.push(hit); }
    }
    if found == 0 { return status("Ни один трек из плейлиста не найден"); }
    library::save(&file, &items);
    with(|s| if let Some(w) = &s.window { show_sidebar(w); });
    if with(|s| s.view == file) { open_view(file); }
    status(&format!("Плейлист «{name}»: найдено {found} из {}", wanted.len()));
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

    // существующие умные плейлисты не перезаписываются
    for (name, rules) in &phone.smart {
        if let Some(file) = smart::file_of(name).filter(|f| system::read(f).is_none()) { system::write(&file, rules.clone()); }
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
