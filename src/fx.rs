//! Эквалайзер, ReplayGain и затухание для кроссфейда поверх декодера.
use crate::{stretch::Stretch, system};
use rodio::{source::SeekError, ChannelCount, SampleRate, Source};
use std::{path::Path, sync::{Arc, atomic::{AtomicU32, Ordering}}, time::Duration};

#[derive(Clone, Copy, Default)]
pub struct Sound { pub eq: i32, pub rg: bool, pub fade: i32, pub speed: i32, pub skip: bool, pub smart: bool }

/// Команда «затухай за столько миллисекунд», 0 — играть обычно.
pub type FadeOut = Arc<AtomicU32>;

impl Sound {
    /// Во сколько раз быстрее обычного; 0 (не задано) считается обычной скоростью.
    pub fn rate(&self) -> f64 { if self.speed == 0 { 1.0 } else { self.speed as f64 / 100.0 } }
}

pub fn load() -> Sound {
    let t = system::read("sound.txt").unwrap_or_default();
    let mut v = t.split_whitespace().map(|x| x.parse::<i32>().unwrap_or(0));
    Sound { eq: v.next().unwrap_or(0).clamp(0, PRESETS.len() as i32 - 1), rg: v.next() == Some(1), fade: v.next().unwrap_or(0).clamp(0, 10), speed: v.next().unwrap_or(100).clamp(50, 200), skip: v.next() == Some(1), smart: v.next() == Some(1) }
}

pub fn save(s: Sound) { system::write("sound.txt", format!("{} {} {} {} {} {}", s.eq, s.rg as i32, s.fade, s.speed, s.skip as i32, s.smart as i32)); }

const FREQ: [f32; 5] = [60.0, 230.0, 910.0, 3600.0, 14000.0];
/// Выкл, бас, вокал, рок, верха (дБ по полосам).
// номер 5 занят «своим», новые пресеты добавляются после него: номера уже сохранены в настройках
const PRESETS: [[f32; 5]; 16] = [
    [0.0; 5], [6.0, 4.0, 0.0, 0.0, 0.0], [-2.0, 0.0, 4.0, 3.0, 0.0], [4.0, 2.0, -1.0, 2.0, 4.0], [0.0, 0.0, 0.0, 3.0, 5.0], [0.0; 5],
    [-1.0, 2.0, 4.0, 2.0, -1.0], [3.0, 2.0, -1.0, 2.0, 3.0], [4.0, 2.0, -2.0, 2.0, 3.0], [5.0, 3.0, 0.0, 2.0, 4.0], [5.0, 3.0, -1.0, 1.0, 3.0],
    [3.0, 1.0, 2.0, 2.0, 2.0], [4.0, 1.0, -2.0, 3.0, 4.0], [-4.0, 0.0, 2.0, 0.0, -4.0], [3.0, 1.0, 0.0, 2.0, 2.0], [-4.0, 0.0, 4.0, 3.0, -2.0],
];

struct Band { c: [f32; 5], z: Vec<[f32; 2]> }

/// Полосы выбранного пресета; 5 — свои.
pub fn gains(eq: i32) -> [f32; 5] {
    match PRESETS.get(eq as usize).filter(|_| eq != 5) {
        Some(p) => *p,
        None => { let v = crate::eq::values(); std::array::from_fn(|i| v[i] as f32) }
    }
}

/// То, что видно на ползунках: полосы выбранного пресета и усиление баса.
pub fn shown(eq: i32) -> Vec<i32> {
    gains(eq).iter().map(|g| *g as i32).chain([crate::eq::values()[5]]).collect()
}

/// Полочный фильтр ниже 100 Гц для усиления баса.
fn low_shelf(db: f32, sr: f32, ch: usize) -> Band {
    let a = 10f32.powf(db / 40.0);
    let w = std::f32::consts::TAU * 100.0 / sr;
    let (cos, k) = (w.cos(), w.sin() * std::f32::consts::SQRT_2 * a.sqrt());
    let a0 = (a + 1.0) + (a - 1.0) * cos + k;
    let c = [a * ((a + 1.0) - (a - 1.0) * cos + k), 2.0 * a * ((a - 1.0) - (a + 1.0) * cos), a * ((a + 1.0) - (a - 1.0) * cos - k),
        -2.0 * ((a - 1.0) + (a + 1.0) * cos), (a + 1.0) + (a - 1.0) * cos - k].map(|x| x / a0);
    Band { c, z: vec![[0.0; 2]; ch] }
}

pub struct Fx<S> { inner: S, bands: Vec<Band>, gain: f32, n: u64, end: u64, out: FadeOut, rate: f64, fade_from: u64, fade_len: u64 }

pub fn replay_gain(path: &Path) -> Option<f32> { crate::gain::tagged(path) }

/// `end` — где обрезать (тишина в конце), `out` — сигнал на затухание для перехода.
pub fn wrap<S: Source>(inner: S, path: &Path, set: Sound, start: Duration, end: Option<Duration>, out: FadeOut) -> Stretch<Fx<S>> {
    let sr = inner.sample_rate().get() as f32;
    let ch = inner.channels().get() as usize;
    let preset = gains(set.eq);
    let bass = crate::eq::values()[5] as f32;
    // запас по уровню, чтобы усиление полос не давало клиппинга
    let mut gain = 10f32.powf(-preset.iter().fold(0f32, |a, &b| a.max(b)) / 20.0) * 10f32.powf(-bass / 20.0);
    // тег важнее замера
    if set.rg { let base = replay_gain(path).or_else(|| crate::loudness::get(path)).unwrap_or(1.0); gain *= crate::gain::apply(path, base); }
    let mut bands: Vec<Band> = FREQ.iter().zip(preset).filter(|(f, db)| *db != 0.0 && **f < sr / 2.0).map(|(&f, db)| {
        let a = 10f32.powf(db / 40.0);
        let w = std::f32::consts::TAU * f / sr;
        let (alpha, cos) = (w.sin() / 1.8, w.cos());
        let a0 = 1.0 + alpha / a;
        Band { c: [(1.0 + alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha / a) / a0], z: vec![[0.0; 2]; ch] }
    }).collect();
    if bass > 0.0 { bands.push(low_shelf(bass, sr, ch)); }
    let frames = |d: Duration| (d.as_secs_f64() * sr as f64) as u64;
    let end = end.map_or(u64::MAX, |d| frames(d) * ch as u64);
    let fx = Fx { inner, bands, gain, n: frames(start) * ch as u64, end, out, rate: set.rate(), fade_from: u64::MAX, fade_len: 1 };
    Stretch::new(fx, (set.rate() * 100.0).round() as i32)
}

impl<S: Source> Iterator for Fx<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.n >= self.end { return None; }
        let mut x = self.inner.next()? * self.gain;
        let ch = self.inner.channels().get() as u64;
        let i = (self.n % ch) as usize;
        for b in &mut self.bands {
            let Some(z) = b.z.get_mut(i) else { continue };
            let y = b.c[0] * x + z[0];
            z[0] = b.c[1] * x - b.c[3] * y + z[1];
            z[1] = b.c[2] * x - b.c[4] * y;
            x = y;
        }
        let frame = self.n / ch;
        // команду проверяем раз в кадр, пока затухание не началось
        if i == 0 && self.fade_from == u64::MAX {
            let ms = self.out.load(Ordering::Relaxed);
            if ms > 0 {
                self.fade_from = frame;
                self.fade_len = (ms as f64 * self.rate / 1000.0 * self.inner.sample_rate().get() as f64).max(1.0) as u64;
            }
        }
        if frame >= self.fade_from {
            x *= (1.0 - (frame - self.fade_from) as f32 / self.fade_len as f32).max(0.0);
        }
        self.n += 1;
        Some(x.clamp(-1.0, 1.0))
    }
}

impl<S: Source> Source for Fx<S> {
    fn current_span_len(&self) -> Option<usize> { self.inner.current_span_len() }
    fn channels(&self) -> ChannelCount { self.inner.channels() }
    fn sample_rate(&self) -> SampleRate { self.inner.sample_rate() }
    fn total_duration(&self) -> Option<Duration> { self.inner.total_duration() }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> { self.inner.try_seek(pos) }
}
