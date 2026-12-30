//! Края треков: тишина в начале и конце, затухание, резкий старт. Нужны для «Пропускать тишину» и «Умного перехода».
use rodio::{Decoder, Source};
use std::{collections::HashMap, fs::File, path::{Path, PathBuf}, sync::{Mutex, mpsc}, time::Duration};

/// Всё в миллисекундах.
#[derive(Clone, Copy, Default, Debug)]
pub struct Edges { pub lead: u64, pub silence: u64, pub fade: u64, pub hard: bool }

const WINDOW: u64 = 50;
const HEAD: u64 = 12_000;
const TAIL: u64 = 20_000;

/// Уровни окон начала и конца трека; первое окно конца начинается в `tail_start`.
pub fn analyze(head: &[f32], tail: &[f32], tail_start: u64, duration: u64) -> Option<Edges> {
    let mut sorted: Vec<f32> = head.iter().chain(tail).copied().collect();
    sorted.sort_by(f32::total_cmp);
    let body = *sorted.get((sorted.len() * 9 / 10).min(sorted.len().checked_sub(1)?))?;
    let (quiet, loud) = ((body * 0.03).max(0.001), body * 0.35);
    // вся проверенная часть тихая: это не край, ничего не режем
    let first = head.iter().position(|&v| v > quiet)?;
    let last = tail.iter().rposition(|&v| v > quiet)?;
    let end = tail_start + (last as u64 + 1) * WINDOW;
    let loud_end = tail.iter().rposition(|&v| v > loud).map_or(tail_start, |i| tail_start + (i as u64 + 1) * WINDOW);
    Some(Edges {
        lead: (first as u64 * WINDOW).min(8_000),
        silence: duration.saturating_sub(end).min(15_000),
        fade: end.saturating_sub(loud_end),
        hard: head.iter().position(|&v| v > loud).is_some_and(|i| (i - first.min(i)) as u64 * WINDOW <= 400),
    })
}

/// Длина перехода, не больше заданной: затухающий конец перекрывается целиком, резкий старт укорачивает наложение.
pub fn smart_fade(set: u64, outgoing: Option<Edges>, incoming: Option<Edges>) -> u64 {
    let fade = outgoing.map_or(0, |e| e.fade);
    let hard = incoming.is_some_and(|e| e.hard);
    let wanted = if fade >= 2_000 { if hard { fade.min(3_000) } else { fade } }
        else if hard { 1_500 }
        else if outgoing.is_some() { fade.max(4_000) }
        else { set };
    wanted.min(set)
}

fn levels(samples: impl Iterator<Item = f32>, window: usize) -> Vec<f32> {
    let (mut out, mut sum, mut count) = (Vec::new(), 0.0f64, 0);
    for v in samples {
        sum += (v * v) as f64;
        count += 1;
        if count == window {
            out.push((sum / count as f64).sqrt() as f32);
            (sum, count) = (0.0, 0);
        }
    }
    out
}

fn measure(path: &Path) -> Option<Edges> {
    let open = || Decoder::try_from(File::open(path).ok()?).ok();
    let mut source = open()?;
    let duration = source.total_duration()?.as_millis() as u64;
    // у совсем коротких треков края не режутся
    if duration < HEAD + TAIL { return None; }
    let per_second = source.sample_rate().get() as usize * source.channels().get() as usize;
    let window = per_second * WINDOW as usize / 1000;
    let head = levels(source.by_ref().take(per_second * (HEAD / 1000) as usize), window);
    let start = duration - TAIL;
    let mut source = open()?;
    source.try_seek(Duration::from_millis(start)).ok()?;
    analyze(&head, &levels(source, window), start, duration)
}

type Cache = HashMap<PathBuf, (u64, Option<Edges>)>; // размер файла и результат
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static QUEUE: Mutex<Option<mpsc::Sender<PathBuf>>> = Mutex::new(None);

fn size(path: &Path) -> u64 { path.metadata().map_or(0, |m| m.len()) }

fn cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    f(CACHE.lock().unwrap().get_or_insert_with(|| {
        crate::system::read("edges.txt").unwrap_or_default().lines().filter_map(|l| {
            let mut p = l.splitn(6, '\t');
            let size = p.next()?.parse().ok()?;
            let e = Edges { lead: p.next()?.parse().ok()?, silence: p.next()?.parse().ok()?, fade: p.next()?.parse().ok()?, hard: p.next()? == "1" };
            Some((PathBuf::from(p.next()?), (size, Some(e))))
        }).collect()
    }))
}

/// Уже измеренное; None, если ещё нет или судить не по чему.
pub fn get(path: &Path) -> Option<Edges> {
    let now = size(path);
    cache(|c| c.get(path).filter(|v| v.0 == now).and_then(|v| v.1))
}

/// Ставит файл в очередь на измерение в фоне (по одному).
pub fn request(path: &Path) {
    let now = size(path);
    if cache(|c| c.get(path).is_some_and(|v| v.0 == now)) { return; }
    // отметка «в работе», чтобы не ставить повторно
    cache(|c| c.insert(path.into(), (now, None)));
    let mut queue = QUEUE.lock().unwrap();
    let sender = queue.get_or_insert_with(|| {
        let (tx, rx) = mpsc::channel::<PathBuf>();
        std::thread::spawn(move || for path in rx {
            let result = measure(&path);
            let size = size(&path);
            let text = cache(|c| {
                c.insert(path, (size, result));
                c.iter().filter_map(|(p, (s, e))| e.map(|e| format!("{s}\t{}\t{}\t{}\t{}\t{}\n", e.lead, e.silence, e.fade, e.hard as u8, p.display()))).collect()
            });
            crate::system::write("edges.txt", text);
        });
        tx
    });
    let _ = sender.send(path.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        // 1 с тишины, затем громко; в конце 2 с затухания и 3 с тишины
        let mut head = vec![0.0; 20];
        head.extend([0.5; 220]);
        let mut tail = vec![0.5; 300];
        tail.extend([0.05; 40]);
        tail.extend([0.0; 60]);
        let e = analyze(&head, &tail, 180_000, 200_000).unwrap();
        assert_eq!((e.lead, e.silence, e.fade, e.hard), (1000, 3000, 2000, true));
        assert!(analyze(&[0.0; 10], &[0.0; 10], 0, 40_000).is_none());
        assert_eq!(smart_fade(6000, Some(e), Some(e)), 2000);
        assert_eq!(smart_fade(6000, None, None), 6000);
        assert_eq!(smart_fade(3000, Some(Edges::default()), None), 3000);
    }
}
