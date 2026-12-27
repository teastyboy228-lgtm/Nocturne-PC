use lofty::{config::WriteOptions, file::{AudioFile, TaggedFileExt}, tag::{Accessor, Tag}};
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

/// (название, исполнитель, альбом) для редактора.
pub fn fields(path: &Path) -> [String; 3] {
    let file = lofty::read_from_path(path).ok();
    let tag = file.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    let get = |v: Option<std::borrow::Cow<str>>| v.map(|v| v.into_owned()).unwrap_or_default();
    [get(tag.and_then(|t| t.title())), get(tag.and_then(|t| t.artist())), get(tag.and_then(|t| t.album()))]
}

pub fn write(path: &Path, [title, artist, album]: [String; 3]) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = lofty::read_from_path(path)?;
    if file.primary_tag_mut().is_none() {
        let kind = file.primary_tag_type();
        file.insert_tag(Tag::new(kind));
    }
    if let Some(tag) = file.primary_tag_mut() {
        if title.is_empty() { tag.remove_title() } else { tag.set_title(title) }
        if artist.is_empty() { tag.remove_artist() } else { tag.set_artist(artist) }
        if album.is_empty() { tag.remove_album() } else { tag.set_album(album) }
    }
    Ok(file.save_to_path(path, WriteOptions::default())?)
}
