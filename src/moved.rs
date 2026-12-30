//! Сопоставление переехавших и переименованных файлов по размеру, длительности и имени.
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Print { pub size: u64, pub ms: u64 }

/// Старый путь -> новый. `known` — отпечатки с прошлого раза, `gone` — пропавшие из них,
/// `present` — файлы библиотеки сейчас. Неоднозначное пропускается.
pub fn matches(known: &HashMap<PathBuf, Print>, gone: &[PathBuf], present: &HashMap<PathBuf, Print>) -> HashMap<PathBuf, PathBuf> {
    let mut found = HashMap::new();
    for old in gone {
        let Some(print) = known.get(old) else { continue };
        let close = |p: &Print| p.ms.abs_diff(print.ms) <= 1000;
        let same_name = |p: &Path| p.file_name() == old.file_name();
        // тот же файл (размер), иначе то же имя: теги изменили и перенесли
        let by_size: Vec<&PathBuf> = present.iter().filter(|(_, p)| p.size == print.size && close(p)).map(|v| v.0).collect();
        let mut list = if by_size.is_empty() {
            present.iter().filter(|(path, p)| same_name(path) && close(p)).map(|v| v.0).collect()
        } else { by_size };
        // из нескольких кандидатов предпочитаем с прежним именем, затем появившиеся только что
        if list.iter().any(|p| same_name(p)) { list.retain(|p| same_name(p)); }
        if list.iter().any(|p| !known.contains_key(*p)) { list.retain(|p| !known.contains_key(*p)); }
        list.sort();
        // разные имена при равном размере — гадать не будем
        if let Some(first) = list.first() {
            if list.iter().all(|p| p.file_name() == first.file_name()) { found.insert(old.clone(), (*first).clone()); }
        }
    }
    // два пропавших на один новый: непонятно, чьи данные переносить
    let mut used = HashSet::new();
    let twice: HashSet<PathBuf> = found.values().filter(|v| !used.insert((*v).clone())).cloned().collect();
    found.retain(|_, new| !twice.contains(new));
    found
}

/// Меняет путь там, где он занимает всю строку или идёт последним после табуляции.
pub fn rewrite(text: &str, map: &HashMap<String, String>) -> Option<String> {
    let mut changed = false;
    let out: String = text.split_inclusive('\n').map(|line| {
        let body = line.trim_end_matches(['\r', '\n']);
        let (head, path) = body.rfind('\t').map_or(("", body), |i| body.split_at(i + 1));
        match map.get(path) {
            Some(new) => { changed = true; format!("{head}{new}{}", &line[body.len()..]) }
            None => line.to_string(),
        }
    }).collect();
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves() {
        let p = |size, ms| Print { size, ms };
        let map = |v: &[(&str, Print)]| v.iter().map(|(a, b)| (PathBuf::from(a), *b)).collect::<HashMap<_, _>>();
        let known = map(&[("old/a.mp3", p(10, 1000)), ("old/b.mp3", p(20, 2000)), ("old/c.mp3", p(30, 3000)), ("old/d.mp3", p(40, 4000)), ("old/e.mp3", p(40, 4000))]);
        let present = map(&[("new/a.mp3", p(10, 1000)), ("new/renamed.mp3", p(20, 2000)), ("new/c.mp3", p(33, 3200)), ("new/x.mp3", p(40, 4000))]);
        let gone: Vec<PathBuf> = known.keys().cloned().collect();
        let found = matches(&known, &gone, &present);
        assert_eq!(found.len(), 3);
        assert_eq!(found[Path::new("old/a.mp3")], PathBuf::from("new/a.mp3"));
        assert_eq!(found[Path::new("old/b.mp3")], PathBuf::from("new/renamed.mp3"));
        assert_eq!(found[Path::new("old/c.mp3")], PathBuf::from("new/c.mp3"));
    }

    #[test]
    fn lines() {
        let map = HashMap::from([("C:\\a.mp3".to_string(), "D:\\a.mp3".to_string())]);
        assert_eq!(rewrite("5\t100\tC:\\a.mp3\nC:\\b.mp3\n", &map).unwrap(), "5\t100\tD:\\a.mp3\nC:\\b.mp3\n");
        assert_eq!(rewrite("42\nC:\\a.mp3", &map).unwrap(), "42\nD:\\a.mp3");
        assert!(rewrite("C:\\b.mp3\n", &map).is_none());
    }
}
