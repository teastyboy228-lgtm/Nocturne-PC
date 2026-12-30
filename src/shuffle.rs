//! Режимы умного перемешивания: любимые, обычные и новые треки в заданной пропорции.
use crate::system;

/// 0 — без пропорций; дальше «Любимые», «Баланс», «Открытия» (как в мобильной версии).
const RATIOS: [[usize; 3]; 4] = [[0; 3], [4, 3, 3], [1, 1, 1], [3, 3, 4]];

pub fn mode() -> usize { system::read("shufflemode.txt").and_then(|t| t.trim().parse().ok()).filter(|m| *m < 4).unwrap_or(0) }

pub fn set_mode(m: usize) { system::write("shufflemode.txt", m.min(3).to_string()); }

/// Группа трека: любимое (избранное или от 5 прослушиваний), обычное (1–4), новое.
pub fn group(favorite: bool, plays: u32) -> usize {
    if favorite || plays >= 5 { 0 } else if plays > 0 { 1 } else { 2 }
}

/// Пересобирает порядок блоками: в каждом группы представлены в пропорции режима, место внутри блока случайно.
/// Порядок внутри группы сохраняется; когда группа кончилась, блоки собираются из остальных.
pub fn compose(order: &mut Vec<usize>, groups: &[usize], mode: usize, mut seed: u64) {
    if mode == 0 || mode >= RATIOS.len() { return; }
    let mut queues: [std::collections::VecDeque<usize>; 3] = Default::default();
    for &i in order.iter() { queues[groups[i]].push_back(i); }
    let total = order.len();
    order.clear();
    while order.len() < total {
        let mut block: Vec<usize> = (0..3).filter(|&g| !queues[g].is_empty()).flat_map(|g| std::iter::repeat_n(g, RATIOS[mode][g])).collect();
        for i in (1..block.len()).rev() {
            seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
            block.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        for g in block {
            if let Some(i) = queues[g].pop_front() { order.push(i); }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ratio_holds_and_nothing_is_lost() {
        let groups: Vec<usize> = (0..300).map(|i| i % 3).collect();
        let mut order: Vec<usize> = (0..300).collect();
        super::compose(&mut order, &groups, 1, 7);
        let first: Vec<usize> = order[..10].iter().map(|&i| groups[i]).collect();
        assert_eq!([0, 1, 2].map(|g| first.iter().filter(|x| **x == g).count()), [4, 3, 3]);
        order.sort();
        assert_eq!(order, (0..300).collect::<Vec<_>>());
    }
}
