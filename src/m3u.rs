//! Плейлисты M3U: разбор и запись, а также дата для имён резервных копий.
use std::path::{Path, PathBuf};

/// Русские плееры часто пишут .m3u в Windows-1251.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|&b| match b {
        0xC0..=0xFF => char::from_u32(0x410 + b as u32 - 0xC0).unwrap_or('?'),
        0xA8 => 'Ё',
        0xB8 => 'ё',
        _ => b as char,
    }).collect())
}

fn unescape(text: &str) -> String {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match code {
            Some(b) => { out.push(b); i += 3; }
            None => { out.push(bytes[i]); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Пути из плейлиста; относительные считаются от папки `base`. Ссылки на радио пропускаются.
pub fn parse(text: &str, base: &Path) -> Vec<PathBuf> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|line| {
        let line = match line.strip_prefix("file:///") {
            Some(uri) => unescape(uri),
            None if line.contains("://") => return None,
            None => line.to_string(),
        };
        // с телефона приходят пути с прямыми чертами
        let path = PathBuf::from(line.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR));
        Some(if path.is_absolute() { path } else { base.join(path) })
    }).collect()
}

/// Треки из папки плейлиста записываются относительно неё, чтобы всё можно было переносить вместе.
pub fn write(items: &[PathBuf], base: &Path) -> String {
    let mut out = String::from("#EXTM3U\r\n");
    for path in items {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        out += &format!("#EXTINF:-1,{name}\r\n{}\r\n", path.strip_prefix(base).unwrap_or(path).display());
    }
    out
}

/// «2026-12-30» по секундам Unix (UTC).
pub fn date(seconds: u64) -> String {
    let z = seconds / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{}-{month:02}-{day:02}", yoe + era * 400 + u64::from(month <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlists() {
        let base = Path::new("/music");
        let got = parse("#EXTM3U\n#EXTINF:1,x\nrock/a.mp3\n/other/b.mp3\nhttp://radio/x\nfile:////c%20d.mp3\n", base);
        assert_eq!(got, ["/music/rock/a.mp3", "/other/b.mp3", "/c d.mp3"].map(PathBuf::from));
        assert_eq!(parse(&write(&got, base), base), got);
        assert_eq!(decode(&[0xCA, 0xE8, 0xED, 0xEE]), "Кино");
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_798_588_800), "2026-12-30");
        assert_eq!(date(1_709_164_800), "2024-02-29");
    }
}
