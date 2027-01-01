//! Цвет обложки: берётся преобладающий оттенок, серое, чёрное и белое почти не учитываются.

pub fn dominant(pixels: impl Iterator<Item = [u8; 3]>) -> [u8; 3] {
    // 24 корзины оттенков: вес и суммы каналов
    let mut hue = [[0u64; 4]; 24];
    let mut all = [0u64; 4];
    for p in pixels {
        let [r, g, b] = p.map(i32::from);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        for (i, c) in p.iter().enumerate() { all[i] += *c as u64; }
        all[3] += 1;
        let chroma = max - min;
        if chroma < 18 || max < 50 { continue; }
        let h = if max == r { 4 * (g - b) / chroma } else if max == g { 8 + 4 * (b - r) / chroma } else { 16 + 4 * (r - g) / chroma };
        let weight = chroma as u64;
        let bin = &mut hue[h.rem_euclid(24) as usize];
        for (i, c) in p.iter().enumerate() { bin[i] += *c as u64 * weight; }
        bin[3] += weight;
    }
    // соседние корзины считаются вместе, чтобы оттенок на границе не дробился
    let near = |i: usize| [hue[(i + 23) % 24], hue[i], hue[(i + 1) % 24]];
    let best = (0..24).max_by_key(|&i| near(i).iter().map(|b| b[3]).sum::<u64>()).unwrap_or(0);
    let sum = near(best).iter().fold([0u64; 4], |mut s, b| { for i in 0..4 { s[i] += b[i]; } s });
    // почти бесцветная обложка — обычное среднее
    let source = if sum[3] > all[3] * 2 { sum } else { all };
    let rgb = [0, 1, 2].map(|i| source[i] / source[3].max(1));
    let top = rgb.into_iter().max().unwrap_or(0).max(1);
    // приглушаем, чтобы белый текст читался
    rgb.map(|v| (v * top.min(185) / top) as u8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn pink_wins_over_blue_and_gray() {
        let pixels = [[240, 170, 200]; 50].into_iter().chain([[150, 190, 230]; 20]).chain([[120, 120, 120]; 100]);
        let [r, g, b] = super::dominant(pixels);
        assert!(r > b && b > g, "{r} {g} {b}");
    }
}
