//! Скрытые папки и треки (файлы на диске не меняются) и поиск дубликатов.
use crate::{library, tags};
use lofty::file::AudioFile;
use std::{collections::BTreeMap, path::{Path, PathBuf}};

/// В hidden.txt по строке на путь: папка скрывает всё, что внутри.
pub fn filter(items: &mut Vec<PathBuf>) {
    crate::scan::filter(items);
    let hidden = library::list("hidden.txt");
    if !hidden.is_empty() { items.retain(|p| !is_hidden(&hidden, p)); }
}

fn is_hidden(hidden: &[PathBuf], p: &Path) -> bool { p.ancestors().any(|a| hidden.iter().any(|h| h == a)) }

pub fn count() -> usize { library::list("hidden.txt").len() }

pub fn add(paths: &[PathBuf]) {
    let mut list = library::list("hidden.txt");
    for p in paths { if !list.contains(p) { list.push(p.clone()); } }
    library::save("hidden.txt", &list);
}

/// Одинаковые «исполнитель - название» и длительность (разница не больше 2 с).
pub fn duplicates() -> Vec<PathBuf> {
    let mut names: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for p in library::tracks("all") {
        let [title, artist, ..] = tags::fields(&p);
        let title = if title.trim().is_empty() { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { title };
        names.entry(format!("{}\t{}", artist.trim().to_lowercase(), title.trim().to_lowercase())).or_default().push(p);
    }
    let mut out = Vec::new();
    for group in names.into_values().filter(|g| g.len() > 1) {
        let timed: Vec<(u64, PathBuf)> = group.into_iter().filter_map(|p| Some((lofty::read_from_path(&p).ok()?.properties().duration().as_secs(), p))).collect();
        for (i, (d, p)) in timed.iter().enumerate() {
            if timed.iter().enumerate().any(|(j, (other, _))| i != j && d.abs_diff(*other) <= 2) { out.push(p.clone()); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn folder_hides_contents() {
        let h = vec!["/m/calls".into()];
        assert!(super::is_hidden(&h, "/m/calls/a.mp3".as_ref()));
        assert!(!super::is_hidden(&h, "/m/calls2/a.mp3".as_ref()));
    }
}
