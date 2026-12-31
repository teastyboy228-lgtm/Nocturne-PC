//! Ручные полосы эквалайзера, усиление баса и три своих пресета.
use crate::system;

/// Пять полос и усиление баса, дБ.
pub type Values = [i32; 6];

fn parse(line: &str) -> Values {
    let mut v = [0; 6];
    for (i, x) in line.split_whitespace().take(6).enumerate() { v[i] = x.parse().unwrap_or(0).clamp(if i == 5 { 0 } else { -12 }, 12); }
    v
}

fn text(v: Values) -> String { v.map(|x| x.to_string()).join(" ") }

pub fn values() -> Values { parse(&system::read("eqcustom.txt").unwrap_or_default()) }

fn save(v: Values) { system::write("eqcustom.txt", text(v)); }

/// Команды из настроек. `shown` — полосы выбранного готового пресета, `eq` — номер пресета (5 — свой).
pub fn command(eq: &mut i32, key: &str, v: i32, shown: [f32; 5]) {
    let mut now = values();
    if let Some(band) = key.strip_prefix("band").and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 5) {
        // правка готового пресета начинается с его значений
        if *eq != 5 { for (to, from) in now.iter_mut().zip(shown) { *to = from as i32; } }
        now[band] = (now[band] + v).clamp(-12, 12);
        *eq = 5;
    } else if let Some(band) = key.strip_prefix("to").and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 6) {
        // ползунок задаёт значение целиком; бас не меняет выбранный пресет
        if band < 5 {
            if *eq != 5 { for (to, from) in now.iter_mut().zip(shown) { *to = from as i32; } }
            now[band] = v.clamp(-12, 12);
            *eq = 5;
        } else {
            now[5] = v.clamp(0, 12);
        }
    } else if key == "bass" {
        now[5] = (now[5] + v).clamp(0, 12);
    } else if key == "eq-reset" {
        now = [0; 6];
        *eq = 0;
    } else {
        let mut slots: Vec<String> = system::read("eqmine.txt").unwrap_or_default().lines().map(String::from).collect();
        slots.resize(3, String::new());
        let Some(slot) = slots.get_mut(v.max(0) as usize) else { return };
        if key == "eq-save" {
            if *eq != 5 { for (to, from) in now.iter_mut().zip(shown) { *to = from as i32; } }
            *slot = text(now);
            system::write("eqmine.txt", slots.join("\n"));
        } else if !slot.is_empty() {
            now = parse(slot);
        } else {
            return;
        }
        *eq = 5;
    }
    save(now);
}
