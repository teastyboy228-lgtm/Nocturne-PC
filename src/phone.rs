//! Разбор резервной копии мобильной версии и сопоставление её треков с файлами на ПК.
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf};

pub struct Sig { pub title: String, pub artist: String, pub ms: u64, pub size: u64 }

#[derive(Default)]
pub struct Phone {
    pub tracks: HashMap<i64, Sig>,
    pub playlists: Vec<(String, Vec<i64>)>,
    pub smart: Vec<(String, String)>, // название и правила в формате ПК
    pub favorites: Vec<i64>,
    pub ratings: HashMap<i64, u8>,
    pub counts: HashMap<i64, u32>,
    pub last: HashMap<i64, u64>, // время последнего прослушивания, секунды
}

/// Файл на ПК.
pub struct Local { pub path: PathBuf, pub title: String, pub artist: String, pub ms: u64, pub size: u64 }

pub fn parse(root: &Value) -> Option<Phone> {
    if root["format"] != "nocturne-backup" || root["version"].as_i64() != Some(1) { return None; }
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let ids = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_i64).collect::<Vec<_>>();
    let entries = |v: &Value| v.as_object().into_iter().flatten()
        .filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.clone()))).collect::<Vec<_>>();
    let mut phone = Phone {
        tracks: entries(&root["tracks"]).into_iter()
            .map(|(id, t)| (id, Sig { title: text(&t["t"]), artist: text(&t["a"]), ms: t["d"].as_u64().unwrap_or(0), size: t["s"].as_u64().unwrap_or(0) }))
            .collect(),
        playlists: root["playlists"].as_array().into_iter().flatten().map(|p| (text(&p["name"]), ids(&p["trackIds"]))).collect(),
        favorites: ids(&root["favorites"]),
        ratings: entries(&root["prefs"]["ratings"]).into_iter()
            .filter_map(|(id, v)| Some((id, v["v"].as_u64().filter(|n| (1..=5).contains(n))? as u8))).collect(),
        counts: entries(&root["counts"]).into_iter().filter_map(|(id, v)| Some((id, v.as_u64()? as u32))).collect(),
        last: HashMap::new(),
        smart: root["prefs"]["smart_playlists"]["rules"]["v"].as_array().into_iter().flatten().filter_map(|v| rule(v.as_str()?)).collect(),
    };
    // строка журнала: трек, время, сколько слушали, засчитано, пропущено
    for row in root["events"].as_array().into_iter().flatten() {
        if row[3].as_i64() != Some(1) { continue; }
        let (Some(id), Some(ms)) = (row[0].as_i64(), row[1].as_u64()) else { continue };
        let e = phone.last.entry(id).or_default();
        *e = (*e).max(ms / 1000);
    }
    Some(phone)
}

/// Правило телефона «оценка;год;дней;жанр». Условия по году на ПК нет, такие пропускаются.
fn rule(line: &str) -> Option<(String, String)> {
    let mut parts = line.splitn(4, ';');
    let rating: u8 = parts.next()?.parse().ok()?;
    let year: u32 = parts.next()?.parse().ok()?;
    let days: u32 = parts.next()?.parse().ok()?;
    let genre = parts.next().unwrap_or_default().replace(['\n', '\r'], " ");
    if year > 0 { return None; }
    let name: Vec<String> = [(rating > 0).then(|| format!("оценка {rating} и выше")), (days > 0).then(|| format!("не слушал {days} дн")),
        (!genre.is_empty()).then(|| genre.clone())].into_iter().flatten().collect();
    let name = if name.is_empty() { "Все треки".into() } else { name.join(", ") };
    Some((name, format!("rating={rating}\nidle={days}\ngenre={genre}\nlimit=200\norder=1\n")))
}

fn key(title: &str, artist: &str) -> (String, String) {
    let clean = |v: &str| v.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let artist = if artist == "<unknown>" { String::new() } else { clean(artist) };
    (clean(title), artist)
}

/// Тот же размер и длительность, иначе то же название и исполнитель. Неоднозначное не берём.
pub fn matches(tracks: &HashMap<i64, Sig>, files: &[Local]) -> HashMap<i64, PathBuf> {
    let mut by_size: HashMap<u64, Vec<&Local>> = HashMap::new();
    let mut by_name: HashMap<(String, String), Vec<&Local>> = HashMap::new();
    for f in files {
        by_size.entry(f.size).or_default().push(f);
        by_name.entry(key(&f.title, &f.artist)).or_default().push(f);
    }
    // копии одного файла в разных папках не считаются разными треками
    let only = |list: Option<&Vec<&Local>>, ms: u64| -> Option<PathBuf> {
        let close: Vec<_> = list?.iter().filter(|f| f.ms.abs_diff(ms) <= 2000).collect();
        let first = close.first()?;
        close.iter().all(|f| f.path.file_name() == first.path.file_name()).then(|| first.path.clone())
    };
    tracks.iter().filter_map(|(&id, s)| {
        let found = (s.size > 0).then(|| only(by_size.get(&s.size), s.ms)).flatten()
            .or_else(|| only(by_name.get(&key(&s.title, &s.artist)), s.ms))?;
        Some((id, found))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import() {
        let root: Value = serde_json::from_str(r#"{"format":"nocturne-backup","version":1,
            "tracks":{"1":{"t":"Song","a":"Kino","d":200000,"s":500},"2":{"t":"Other","a":"<unknown>","d":100000,"s":900},"3":{"t":"Gone","a":"x","d":1,"s":1}},
            "playlists":[{"id":"p","name":"Мой","trackIds":[1,2,3]}],"favorites":[2],
            "prefs":{"ratings":{"1":{"t":"i","v":4},"2":{"t":"i","v":0}}},"counts":{"1":7},
            "events":[[1,5000000,1,1,0],[1,9000000,1,0,1]]}"#).unwrap();
        let p = parse(&root).unwrap();
        assert_eq!((p.ratings.len(), p.ratings[&1], p.counts[&1], p.last[&1]), (1, 4, 7, 5000));
        let local = |path: &str, title: &str, artist: &str, ms, size| Local { path: path.into(), title: title.into(), artist: artist.into(), ms, size };
        let files = [local("a/1.mp3", "renamed", "", 200500, 500), local("a/2.mp3", "other", "", 101000, 1), local("b/2.mp3", "Other", "", 100000, 2)];
        let m = matches(&p.tracks, &files);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&1], PathBuf::from("a/1.mp3"));
        assert!(parse(&serde_json::json!({"format": "x"})).is_none());
    }
}
