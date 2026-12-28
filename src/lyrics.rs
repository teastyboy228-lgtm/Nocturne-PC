//! Тексты песен: файл .lrc рядом с треком или тег. Всё локально.
use lofty::{file::TaggedFileExt, tag::ItemKey};
use crate::system;
use std::path::{Path, PathBuf};

/// Строка текста; `at` — секунды от начала, если текст синхронизирован.
pub struct Line { pub at: Option<f32>, pub text: String }

/// Старые .lrc бывают в UTF-16 или Windows-1251.
fn decode(b: &[u8]) -> String {
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
    }
    if let Ok(t) = std::str::from_utf8(b) { return t.trim_start_matches('\u{feff}').into(); }
    b.iter().map(|&c| match c {
        0xC0..=0xFF => char::from_u32(0x410 + (c - 0xC0) as u32).unwrap_or('?'),
        0xA8 => 'Ё',
        0xB8 => 'ё',
        _ => c as char,
    }).collect()
}

fn time(tag: &str) -> Option<f32> {
    let (m, s) = tag.split_once(':')?;
    Some(m.trim().parse::<u32>().ok()? as f32 * 60.0 + s.trim().parse::<f32>().ok()?)
}

pub fn parse(text: &str) -> Vec<Line> {
    let (mut synced, mut plain) = (Vec::new(), Vec::new());
    for raw in text.lines() {
        let (mut rest, mut times, mut meta) = (raw.trim(), Vec::new(), false);
        // в начале строки может стоять несколько меток [мм:сс.сс]
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match time(tag) {
                Some(t) => times.push(t),
                None if tag.contains(':') => meta = true,
                None => break,
            }
            rest = tail.trim();
        }
        for t in &times { synced.push(Line { at: Some(*t), text: rest.into() }); }
        if times.is_empty() && !meta { plain.push(Line { at: None, text: rest.into() }); }
    }
    if synced.is_empty() { return plain; }
    synced.sort_by(|a, b| a.at.unwrap_or(0.0).total_cmp(&b.at.unwrap_or(0.0)));
    synced
}

/// Папка для текстов, выбранная в настройках.
pub fn folder() -> Option<PathBuf> {
    system::read("lyrics_dir.txt").filter(|t| !t.is_empty()).map(PathBuf::from)
}

pub fn set_folder(dir: Option<&Path>) {
    system::write("lyrics_dir.txt", dir.map_or_else(String::new, |d| d.display().to_string()));
}

fn in_folder(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_stem()?.to_os_string();
    name.push(".lrc");
    Some(folder()?.join(name))
}

/// Куда сохранять найденный текст: в выбранную папку или рядом с треком.
pub fn target(path: &Path) -> PathBuf {
    in_folder(path).unwrap_or_else(|| path.with_extension("lrc"))
}

pub fn load(path: &Path) -> Vec<Line> {
    let saved = std::fs::read(path.with_extension("lrc")).ok().or_else(|| std::fs::read(in_folder(path)?).ok());
    if let Some(bytes) = saved { return parse(&decode(&bytes)); }
    let text = lofty::read_from_path(path).ok().and_then(|f| {
        let tag = f.primary_tag().or_else(|| f.first_tag())?;
        tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics)).map(String::from)
    });
    text.map_or_else(Vec::new, |t| parse(&t))
}
