use lofty::{file::TaggedFileExt, tag::Accessor};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::path::Path;

#[derive(Default)]
pub struct Info { pub title: String, pub artist: String }

pub fn read(path: &Path) -> Info {
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = lofty::read_from_path(path).ok();
    let tag = file.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    Info {
        title: tag.and_then(|t| t.title()).map(|v| v.into_owned()).filter(|v| !v.is_empty()).unwrap_or(stem),
        artist: tag.and_then(|t| t.artist()).map(|v| v.into_owned()).unwrap_or_default(),
    }
}

/// Обложка декодируется только для открытого окна и сразу уменьшается.
pub fn cover(path: &Path) -> Image {
    let decode = || {
        let file = lofty::read_from_path(path).ok()?;
        let tag = file.primary_tag().or_else(|| file.first_tag())?;
        let small = image::load_from_memory(tag.pictures().first()?.data()).ok()?.thumbnail(192, 192).into_rgba8();
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(small.as_raw(), small.width(), small.height());
        Some(Image::from_rgba8(buf))
    };
    decode().unwrap_or_default()
}
