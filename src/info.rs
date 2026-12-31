//! Окно с информацией о треке.
use crate::{library, tags};
use lofty::file::AudioFile;
use std::path::Path;

pub fn show(path: &Path) {
    let [title, artist, album] = tags::fields(path);
    let mut text = format!("Название: {title}\nИсполнитель: {artist}\nАльбом: {album}\n");
    if let Ok(file) = lofty::read_from_path(path) {
        let p = file.properties();
        let secs = p.duration().as_secs();
        text += &format!("Длительность: {}:{:02}\n", secs / 60, secs % 60);
        if let Some(rate) = p.audio_bitrate() { text += &format!("Битрейт: {rate} кбит/с\n"); }
        if let Some(hz) = p.sample_rate() { text += &format!("Частота: {hz} Гц\n"); }
    }
    let size = path.metadata().map_or(0, |m| m.len()) as f64 / 1_048_576.0;
    let plays = library::stats().get(path).map_or(0, |v| v.0);
    text += &format!("Размер: {size:.1} МБ\nПрослушиваний: {plays}\n\n{}", path.display());
    rfd::MessageDialog::new().set_title("О треке").set_description(text).show();
}
