//! Обложки плейлистов: своя картинка, а без неё обложка первого трека.
use crate::{system, views};
use std::{cell::RefCell, collections::HashMap, path::{Path, PathBuf}};

thread_local!(static SHOWN: RefCell<HashMap<String, slint::Image>> = Default::default());

fn file(key: &str) -> Option<PathBuf> {
    let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    system::file("covers").map(|d| d.join(format!("pl-{hash:016x}.jpg")))
}

fn custom(key: &str) -> Option<slint::Image> {
    if let Some(image) = SHOWN.with_borrow(|c| c.get(key).cloned()) { return Some(image); }
    let i = image::open(file(key)?).ok()?.into_rgba8();
    let image = slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()));
    SHOWN.with_borrow_mut(|c| c.insert(key.into(), image.clone()));
    Some(image)
}

pub fn cover(key: &str, first: &Path) -> slint::Image { custom(key).unwrap_or_else(|| views::cached_cover(first)) }

/// Для боковой панели: пустая картинка, если показать нечего.
pub fn of(key: &str) -> slint::Image {
    custom(key).unwrap_or_else(|| crate::library::tracks(key).first().map_or_else(Default::default, |p| views::cached_cover(p)))
}

/// Выбор картинки; уменьшенная копия хранится в папке плеера.
pub fn choose(key: &str) {
    let Some(source) = rfd::FileDialog::new().add_filter("Картинка", &["jpg", "jpeg", "png"]).pick_file() else { return };
    let (Some(target), Ok(picture)) = (file(key), image::open(source)) else { return };
    if target.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && picture.thumbnail(500, 500).into_rgb8().save(target).is_ok() {
        SHOWN.with_borrow_mut(|c| c.remove(key));
    }
}

pub fn reset(key: &str) {
    if let Some(f) = file(key) { let _ = std::fs::remove_file(f); }
    SHOWN.with_borrow_mut(|c| c.remove(key));
}
