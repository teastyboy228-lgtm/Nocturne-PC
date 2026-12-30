//! Персонализация: акцент по обложке, размытый фон и разделы главной.
use crate::*;

#[derive(Clone, Copy)]
pub struct Personal { pub accent: bool, pub blur: bool, pub shelves: [bool; 4], pub order: [u8; 4] }

/// Порядок разделов из строки вроде «2013»; испорченная запись даёт обычный порядок.
pub fn order(text: &str) -> [u8; 4] {
    let digits: Vec<u8> = text.bytes().filter_map(|b| b.checked_sub(b'0')).collect();
    match <[u8; 4]>::try_from(digits) {
        Ok(v) if (0..4).all(|id| v.contains(&id)) => v,
        _ => [0, 1, 2, 3],
    }
}

pub fn load() -> Personal {
    let text = system::read("personal.txt").unwrap_or_default();
    let v: Vec<bool> = text.split_whitespace().map(|x| x == "1").collect();
    let get = |i: usize, default: bool| v.get(i).copied().unwrap_or(default);
    Personal { accent: get(0, false), blur: get(1, false), shelves: std::array::from_fn(|i| get(i + 2, true)), order: order(text.split_whitespace().nth(6).unwrap_or_default()) }
}

fn save(p: Personal) {
    let all = [p.accent, p.blur].into_iter().chain(p.shelves);
    let flags = all.map(|v| if v { "1" } else { "0" }).collect::<Vec<_>>().join(" ");
    system::write("personal.txt", format!("{flags} {}", p.order.map(|id| id.to_string()).concat()));
}

pub fn apply(w: &Main) {
    let p = load();
    crate::custom::apply(w);
    w.global::<Th>().set_from_cover(p.accent);
    w.set_blur_bg(p.blur);
    w.set_shelves(model(p.order.iter().map(|&id| ShelfRow { id: id as i32, on: p.shelves[id as usize] }).collect()));
}

pub fn set(what: slint::SharedString, on: bool) {
    let mut p = load();
    match what.as_str() {
        "accent" => p.accent = on,
        "blur" => p.blur = on,
        // «shelf2» — показать или скрыть, «up2» — поднять на строку
        other => {
            let id = |prefix| other.strip_prefix(prefix).and_then(|v| v.parse::<u8>().ok()).filter(|&v| v < 4);
            if let Some(id) = id("shelf") { p.shelves[id as usize] = on; }
            if let Some(at) = id("up").and_then(|v| p.order.iter().position(|&o| o == v)).filter(|&at| at > 0) { p.order.swap(at, at - 1); }
        }
    }
    save(p);
    with(|s| {
        s.big_of = None;
        if let Some(w) = &s.window { apply(w); }
    });
    update();
}

/// Цвет акцента из среднего цвета обложки: ярче и насыщеннее, серое остаётся светло-серым.
pub fn vivid(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let max = r.max(g).max(b) as f32;
    let spread = max - r.min(g).min(b) as f32;
    let saturation = if spread < 16.0 { spread / max.max(1.0) } else { (spread / max * 1.4).clamp(0.45, 0.65) };
    let channel = |c: u8| {
        let distance = if spread > 0.0 { (max - c as f32) / spread } else { 0.0 };
        (240.0 * (1.0 - saturation * distance)).round() as u8
    };
    (channel(r), channel(g), channel(b))
}

/// Размытая крупная копия обложки для фона.
pub fn backdrop(cover: &slint::Image) -> slint::Image {
    let Some(pixels) = cover.to_rgba8() else { return slint::Image::default() };
    let Some(small) = image::RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec()) else { return slint::Image::default() };
    let soft = image::imageops::blur(&image::imageops::thumbnail(&small, 40, 40), 2.5);
    let big = image::imageops::resize(&soft, 640, 640, image::imageops::FilterType::Triangle);
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(big.as_raw(), big.width(), big.height()))
}
