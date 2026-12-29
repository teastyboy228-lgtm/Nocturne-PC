//! Оценки треков и умные плейлисты. Оценки лежат в ratings.txt, сами файлы не меняются.
use crate::*;
use std::{collections::{hash_map::DefaultHasher, HashMap}, hash::{Hash, Hasher}};

pub fn ratings() -> HashMap<PathBuf, u8> {
    system::read("ratings.txt").unwrap_or_default().lines().filter_map(|l| {
        let (n, path) = l.split_once('\t')?;
        Some((PathBuf::from(path), n.parse().ok()?))
    }).collect()
}

/// Ставит оценку 1–5, 0 снимает.
pub fn rate(path: &Path, stars: u8) {
    let mut all = ratings();
    if stars == 0 { all.remove(path); } else { all.insert(path.into(), stars.min(5)); }
    system::write("ratings.txt", all.iter().map(|(p, n)| format!("{n}\t{}\n", p.display())).collect());
}

pub fn stars(n: u8) -> String { "★".repeat(n as usize) }

/// Правила умного плейлиста; пустые и нулевые поля не учитываются.
#[derive(Default)]
struct Rule { rating: u8, artist: String, genre: String, plays: u32, idle: u64, added: u64, limit: usize, order: i32 }

pub fn file_of(name: &str) -> Option<String> {
    let clean: String = name.chars().filter(|c| !r#"\/:*?"<>|."#.contains(*c)).collect();
    (!clean.trim().is_empty()).then(|| format!("smart/{}.txt", clean.trim()))
}

pub fn names() -> Vec<String> {
    let Some(dir) = system::file("smart") else { return Vec::new() };
    let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| e.path().file_stem().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn load(name: &str) -> Rule {
    let text = file_of(name).and_then(|f| system::read(&f)).unwrap_or_default();
    let mut r = Rule::default();
    for (key, v) in text.lines().filter_map(|l| l.split_once('=')) {
        match key {
            "rating" => r.rating = v.parse().unwrap_or(0),
            "artist" => r.artist = v.into(),
            "genre" => r.genre = v.into(),
            "plays" => r.plays = v.parse().unwrap_or(0),
            "idle" => r.idle = v.parse().unwrap_or(0),
            "added" => r.added = v.parse().unwrap_or(0),
            "limit" => r.limit = v.parse().unwrap_or(0),
            "order" => r.order = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    r
}

/// Когда файл появился в папке (или был изменён, если это позже).
fn added(p: &Path) -> u64 {
    let secs = |t: std::io::Result<SystemTime>| t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    p.metadata().map_or(0, |m| secs(m.created()).max(secs(m.modified())))
}

pub fn tracks(name: &str) -> Vec<PathBuf> {
    let rule = load(name);
    let (rated, stats, now) = (ratings(), library::stats(), library::now());
    let tags = if rule.artist.is_empty() && rule.genre.is_empty() { HashMap::new() } else { index::artists_genres() };
    let has = |value: &str, part: &str| part.is_empty() || value.to_lowercase().contains(&part.trim().to_lowercase());
    let mut items = library::tracks("all");
    items.retain(|p| {
        let (plays, last) = stats.get(p).copied().unwrap_or_default();
        let (artist, genre) = tags.get(p).map_or(("", ""), |(a, g)| (a.as_str(), g.as_str()));
        rated.get(p).copied().unwrap_or(0) >= rule.rating
            && has(artist, &rule.artist) && has(genre, &rule.genre)
            && plays >= rule.plays
            // ни разу не слушанный тоже «давно не слушанный»
            && (rule.idle == 0 || now.saturating_sub(last) >= rule.idle * 86_400)
            && (rule.added == 0 || now.saturating_sub(added(p)) <= rule.added * 86_400)
    });
    let count = |p: &PathBuf| stats.get(p).map_or(0, |v| v.0);
    let last = |p: &PathBuf| stats.get(p).map_or(0, |v| v.1);
    match rule.order {
        // случайный порядок меняется раз в сутки, чтобы очередь переживала перезапуск
        1 => items.sort_by_cached_key(|p| { let mut h = DefaultHasher::new(); (p, now / 86_400).hash(&mut h); h.finish() }),
        2 => items.sort_by_key(|p| std::cmp::Reverse(count(p))),
        3 => items.sort_by_key(last),
        4 => items.sort_by_cached_key(|p| std::cmp::Reverse(added(p))),
        5 => items.sort_by_key(|p| std::cmp::Reverse(rated.get(p).copied().unwrap_or(0))),
        _ => {}
    }
    if rule.limit > 0 { items.truncate(rule.limit); }
    items
}

/// Нужны ли правилу теги (тогда их стоит обновить в фоне).
pub fn needs_tags(name: &str) -> bool {
    let r = load(name);
    !r.artist.is_empty() || !r.genre.is_empty()
}

/// Открывает форму: пустую или с правилами существующего плейлиста.
fn edit(name: &str) {
    let rule = if name.is_empty() { Rule::default() } else { load(name) };
    with(|s| {
        s.smart_old = (!name.is_empty()).then(|| name.into());
        let Some(w) = &s.window else { return };
        let number = |n: u64| if n == 0 { slint::SharedString::new() } else { n.to_string().into() };
        w.set_sm_name(name.into());
        w.set_sm_rating(rule.rating as i32);
        w.set_sm_artist(rule.artist.as_str().into());
        w.set_sm_genre(rule.genre.as_str().into());
        w.set_sm_plays(number(rule.plays as u64));
        w.set_sm_idle(number(rule.idle));
        w.set_sm_added(number(rule.added));
        w.set_sm_limit(number(rule.limit as u64));
        w.set_sm_order(rule.order);
        w.set_sm_status("".into());
    });
    open_view("smart-edit".into());
}

fn save() {
    let saved = with(|s| {
        let w = s.window.as_ref()?;
        let name = w.get_sm_name().trim().to_string();
        let Some(file) = file_of(&name) else {
            w.set_sm_status("Введите название".into());
            return None;
        };
        let renamed = s.smart_old.as_ref().and_then(|old| file_of(old)).filter(|old| old.to_lowercase() != file.to_lowercase());
        if s.smart_old.as_ref().and_then(|old| file_of(old)).map(|f| f.to_lowercase()) != Some(file.to_lowercase())
            && system::read(&file).is_some() {
            w.set_sm_status("Такое название уже есть".into());
            return None;
        }
        let number = |v: slint::SharedString| v.trim().parse::<u32>().unwrap_or(0);
        let line = |v: slint::SharedString| v.replace(['\n', '\r'], " ");
        system::write(&file, format!("rating={}\nartist={}\ngenre={}\nplays={}\nidle={}\nadded={}\nlimit={}\norder={}\n",
            w.get_sm_rating(), line(w.get_sm_artist()), line(w.get_sm_genre()), number(w.get_sm_plays()),
            number(w.get_sm_idle()), number(w.get_sm_added()), number(w.get_sm_limit()), w.get_sm_order()));
        if let Some(old) = renamed.and_then(|f| system::file(&f)) { let _ = std::fs::remove_file(old); }
        show_sidebar(w);
        // имя файла могло потерять запрещённые знаки
        Path::new(&file).file_stem().map(|n| format!("smart:{}", n.to_string_lossy()))
    });
    if let Some(view) = saved { open_view(view); }
}

pub(crate) fn action(action: slint::SharedString) {
    match action.as_str() {
        "new" => edit(""),
        "edit" => if let Some(name) = with(|s| s.view.strip_prefix("smart:").map(String::from)) { edit(&name) },
        "save" => save(),
        _ => {}
    }
}
