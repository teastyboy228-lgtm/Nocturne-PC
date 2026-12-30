//! Настройки выравнивания громкости и кроссфейда внутри альбома.
use crate::{system, tags};
use lofty::{file::TaggedFileExt, tag::ItemKey};
use std::path::Path;

/// [по альбомам, общая поправка дБ, защита от перегрузки, не смешивать альбом]
pub fn values() -> [i32; 4] {
    let text = system::read("gain.txt").unwrap_or_default();
    let mut v = [0, 0, 1, 0];
    for (to, from) in v.iter_mut().zip(text.split_whitespace()) { *to = from.parse().unwrap_or(*to); }
    v
}

pub fn command(key: &str, delta: i32) {
    let mut v = values();
    match key {
        "album" => v[0] ^= 1,
        "preamp" => v[1] = (v[1] + delta).clamp(-12, 12),
        "clip" => v[2] ^= 1,
        "same" => v[3] ^= 1,
        _ => return,
    }
    system::write("gain.txt", v.map(|x| x.to_string()).join(" "));
}

/// Множитель по тегам ReplayGain; None — тегов нет.
pub fn tagged(path: &Path) -> Option<f32> {
    let album = values()[0] == 1;
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let number = |k: ItemKey| tag.get_string(k)?.split_whitespace().next()?.parse::<f32>().ok();
    let db = album.then(|| number(ItemKey::ReplayGainAlbumGain)).flatten().or_else(|| number(ItemKey::ReplayGainTrackGain))?;
    Some(10f32.powf(db / 20.0).min(2.0))
}

fn peak(path: &Path) -> Option<f32> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let key = if values()[0] == 1 && tag.get_string(ItemKey::ReplayGainAlbumPeak).is_some() { ItemKey::ReplayGainAlbumPeak } else { ItemKey::ReplayGainTrackPeak };
    tag.get_string(key)?.trim().parse().ok().filter(|p| *p > 0.0)
}

/// Общая поправка и защита: без известного пика громкость поправкой не поднимается.
pub fn limit(base: f32, preamp_db: i32, clip: bool, peak: Option<f32>) -> f32 {
    let wanted = base * 10f32.powf(preamp_db as f32 / 20.0);
    match (clip, peak) {
        (false, _) => wanted,
        (true, Some(p)) => wanted.min(1.0 / p),
        (true, None) => wanted.min(base.max(1.0)),
    }
}

pub fn apply(path: &Path, base: f32) -> f32 {
    let [_, preamp, clip, _] = values();
    limit(base, preamp, clip == 1, peak(path))
}

/// Соседние треки одного альбома: одна папка и один непустой тег альбома.
pub fn same_album(a: &Path, b: &Path) -> bool {
    if values()[3] != 1 || a.parent() != b.parent() { return false; }
    let album = tags::fields(a)[2].clone();
    !album.is_empty() && album == tags::fields(b)[2]
}
