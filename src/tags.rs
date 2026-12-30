use lofty::{config::WriteOptions, file::{AudioFile, TaggedFileExt}, picture::{MimeType, Picture, PictureType}, tag::{Accessor, Tag}};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::path::Path;

#[derive(Default)]
pub struct Info { pub title: String, pub artist: String, pub album: String }

pub fn read(path: &Path) -> Info {
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = lofty::read_from_path(path).ok();
    let tag = file.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    Info {
        title: tag.and_then(|t| t.title()).map(|v| v.into_owned()).filter(|v| !v.is_empty()).unwrap_or(stem),
        artist: tag.and_then(|t| t.artist()).map(|v| v.into_owned()).unwrap_or_default(),
        album: tag.and_then(|t| t.album()).map(|v| v.into_owned()).unwrap_or_default(),
    }
}

/// Обложка декодируется только для открытого окна и сразу уменьшается.
pub fn cover(path: &Path) -> Image { cover_sized(path, 192) }

pub fn cover_sized(path: &Path, size: u32) -> Image {
    let data = lofty::read_from_path(path).ok().and_then(|file| {
        let tag = file.primary_tag().or_else(|| file.first_tag())?;
        Some(tag.pictures().first()?.data().to_vec())
    }).or_else(|| {
        // обложка, загруженная из интернета для всей библиотеки
        let [_, artist, album] = fields(path);
        std::fs::read(crate::covers::cached(&artist, &album)?).ok()
    });
    data.map_or_else(Image::default, |d| sized(&d, size))
}

pub fn picture(data: &[u8]) -> Image { sized(data, 192) }

fn sized(data: &[u8], size: u32) -> Image {
    let Ok(img) = image::load_from_memory(data) else { return Image::default() };
    let small = img.thumbnail(size, size).into_rgba8();
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(small.as_raw(), small.width(), small.height()))
}

pub fn seconds(path: &Path) -> u64 {
    lofty::read_from_path(path).map_or(0, |f| f.properties().duration().as_secs())
}

/// (название, исполнитель, альбом) для редактора.
pub fn fields(path: &Path) -> [String; 3] {
    let file = lofty::read_from_path(path).ok();
    let tag = file.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    let get = |v: Option<std::borrow::Cow<str>>| v.map(|v| v.into_owned()).unwrap_or_default();
    [get(tag.and_then(|t| t.title())), get(tag.and_then(|t| t.artist())), get(tag.and_then(|t| t.album()))]
}

pub fn write(path: &Path, [title, artist, album]: [String; 3], cover: Option<&[u8]>) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = lofty::read_from_path(path)?;
    if file.primary_tag_mut().is_none() {
        let kind = file.primary_tag_type();
        file.insert_tag(Tag::new(kind));
    }
    if let Some(tag) = file.primary_tag_mut() {
        if title.is_empty() { tag.remove_title() } else { tag.set_title(title) }
        if artist.is_empty() { tag.remove_artist() } else { tag.set_artist(artist) }
        if album.is_empty() { tag.remove_album() } else { tag.set_album(album) }
        if let Some(data) = cover {
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(Picture::unchecked(data.to_vec()).pic_type(PictureType::CoverFront).mime_type(MimeType::Jpeg).build());
        }
    }
    Ok(file.save_to_path(path, WriteOptions::default())?)
}
