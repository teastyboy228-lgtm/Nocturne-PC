//! Оформление: цвета, шрифт, скругления, фон, тема по времени, кнопки панели и профили.
use crate::{system, Main, Th};
use slint::ComponentHandle;
use std::time::Duration;

/// look_custom.txt: по строке на цвет, скругление (0–2), затемнение (%), путь к картинке,
/// цвет текста, шрифт, тема по времени (1), скрытые кнопки панели (биты).
fn load() -> [String; 9] {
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
    let [hex, round, dim, path, text, font, auto, hidden, full] = load();
    let th = w.global::<Th>();
    let picked = color(&hex);
    th.set_use_custom(picked.is_some());
    if let Some((r, g, b)) = picked { th.set_custom(slint::Color::from_rgb_u8(r, g, b)); }
    let round: i32 = round.parse().unwrap_or(1).clamp(0, 2);
    th.set_round([0.0, 1.0, 1.8][round as usize]);
    w.set_round_level(round);
    let ink = color(&text);
    th.set_use_text(ink.is_some());
    th.set_full_cover(full == "1");
    if let Some((r, g, b)) = ink { th.set_custom_text(slint::Color::from_rgb_u8(r, g, b)); }
    w.set_font_name(font.into());
    let hidden: u32 = hidden.parse().unwrap_or(0);
    w.set_hide_bar(crate::views::model((0..6).map(|i| hidden & (1 << i) != 0).collect()));
    w.set_time_theme(auto == "1");
    TIMER.with(|t| {
        if auto != "1" { return t.stop(); }
        let weak = w.as_weak();
        t.start(slint::TimerMode::Repeated, Duration::from_secs(60), move || { if let Some(w) = weak.upgrade() { by_time(&w); } });
        // после того как выставлена сохранённая тема
        let weak = w.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || { if let Some(w) = weak.upgrade() { by_time(&w); } });
    });
    w.set_wall_dim(dim.parse().unwrap_or(70).clamp(30, 90));
    // картинка уменьшается, чтобы не занимать лишнюю память
    let image = (!path.is_empty()).then(|| image::open(&path).ok()).flatten().map(|i| i.thumbnail(1600, 1000).into_rgba8());
    w.set_has_wall(image.is_some());
    w.set_wall(image.map_or_else(Default::default, |i| slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()))));
}

thread_local!(static TIMER: slint::Timer = slint::Timer::default());

/// Светлая тема с 7 до 19 часов, в остальное время выбранная тёмная.
fn by_time(w: &Main) {
    #[cfg(windows)]
    let hour = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour;
    #[cfg(not(windows))]
    let hour = 12;
    let saved = system::load_look().0;
    w.global::<Th>().set_mode(if (7..19).contains(&hour) { 2 } else if saved == 1 { 1 } else { 0 });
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
        "text" => if arg.is_empty() || color(arg).is_some() { v[4] = arg.into() },
        "font" => v[5] = arg.into(),
        "full" => v[8] = if v[8] == "1" { "0".into() } else { "1".into() },
        "time" => {
            v[6] = if v[6] == "1" { "0".into() } else { "1".into() };
            if v[6] == "0" { w.global::<Th>().set_mode(system::load_look().0); }
        }
        "button" => v[7] = (v[7].parse::<u32>().unwrap_or(0) ^ (1 << arg.parse::<u32>().unwrap_or(0).min(5))).to_string(),
        // профиль: первая строка — тема и акцент, дальше look_custom.txt
        "save" => {
            let th = w.global::<Th>();
            return system::write(&format!("lookprofile{arg}.txt"), format!("{} {}\n{}", th.get_mode(), th.get_pick(), v.join("\n")));
        }
        "load" => {
            let Some(saved) = system::read(&format!("lookprofile{arg}.txt")) else { return };
            let Some((theme, rest)) = saved.split_once('\n') else { return };
            let mut n = theme.split_whitespace().filter_map(|x| x.parse::<i32>().ok());
            let (mode, pick) = (n.next().unwrap_or(0).clamp(0, 2), n.next().unwrap_or(0).clamp(0, 16));
            let th = w.global::<Th>();
            th.set_mode(mode);
            th.set_pick(pick);
            system::save_look(mode, pick, system::load_look().2);
            system::write("look_custom.txt", rest.into());
            return apply(w);
        }
        _ => return,
    }
    system::write("look_custom.txt", v.join("\n"));
    apply(w);
}
