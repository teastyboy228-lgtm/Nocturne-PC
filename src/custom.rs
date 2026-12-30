//! Свой цвет акцента, скругления и фоновая картинка.
use crate::{system, Main, Th};
use slint::ComponentHandle;

/// look_custom.txt: по строке на цвет, скругление (0–2), затемнение (%), путь к картинке.
fn load() -> [String; 4] {
    let text = system::read("look_custom.txt").unwrap_or_default();
    let mut lines = text.lines().map(String::from);
    std::array::from_fn(|_| lines.next().unwrap_or_default())
}

pub fn color(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub fn apply(w: &Main) {
    let [hex, round, dim, path] = load();
    let th = w.global::<Th>();
    let picked = color(&hex);
    th.set_use_custom(picked.is_some());
    if let Some((r, g, b)) = picked { th.set_custom(slint::Color::from_rgb_u8(r, g, b)); }
    let round: i32 = round.parse().unwrap_or(1).clamp(0, 2);
    th.set_round([0.0, 1.0, 1.8][round as usize]);
    w.set_round_level(round);
    w.set_wall_dim(dim.parse().unwrap_or(70).clamp(30, 90));
    // картинка уменьшается, чтобы не занимать лишнюю память
    let image = (!path.is_empty()).then(|| image::open(&path).ok()).flatten().map(|i| i.thumbnail(1600, 1000).into_rgba8());
    w.set_has_wall(image.is_some());
    w.set_wall(image.map_or_else(Default::default, |i| slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()))));
}

pub fn command(w: &Main, what: &str, arg: &str) {
    let mut v = load();
    match what {
        "accent" => if arg.is_empty() || color(arg).is_some() { v[0] = arg.into() },
        "round" => v[1] = arg.into(),
        "dim" => v[2] = (v[2].parse::<i32>().unwrap_or(70) + arg.parse::<i32>().unwrap_or(0)).clamp(30, 90).to_string(),
        "wall" => match rfd::FileDialog::new().add_filter("Картинка", &["jpg", "jpeg", "png"]).pick_file() {
            Some(p) => v[3] = p.display().to_string(),
            None => return,
        },
        "no-wall" => v[3].clear(),
        _ => return,
    }
    system::write("look_custom.txt", v.join("\n"));
    apply(w);
}
