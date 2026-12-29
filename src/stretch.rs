//! Скорость без изменения высоты тона (WSOLA): звук режется на отрезки по 40 мс,
//! которые накладываются внахлёст там, где волны лучше всего совпадают.
use rodio::{source::SeekError, ChannelCount, SampleRate, Source};
use std::time::Duration;

pub struct Stretch<S> {
    inner: S,
    speed: f64,
    ch: usize,
    seg: usize,  // длины в кадрах
    ovl: usize,
    seek: usize,
    input: Vec<f32>,
    pos: f64,          // начало следующего отрезка внутри input
    end: Option<usize>, // сколько кадров в input настоящих, когда источник кончился
    tail: Vec<f32>,
    out: Vec<f32>,
    read: usize,
}

impl<S: Source> Stretch<S> {
    pub fn new(inner: S, percent: i32) -> Self {
        let sr = inner.sample_rate().get() as usize;
        let ch = inner.channels().get() as usize;
        Stretch {
            speed: percent as f64 / 100.0, ch, seg: sr * 40 / 1000, ovl: sr * 10 / 1000, seek: sr * 15 / 1000,
            input: Vec::new(), pos: 0.0, end: None, tail: Vec::new(), out: Vec::new(), read: 0, inner,
        }
    }

    fn fill(&mut self) -> bool {
        self.out.clear();
        self.read = 0;
        let ch = self.ch;
        // отыгранное начало буфера больше не нужно
        let drop = (self.pos as usize).min(self.input.len() / ch);
        self.input.drain(..drop * ch);
        self.pos -= drop as f64;
        if let Some(end) = &mut self.end { *end = end.saturating_sub(drop); }
        let at = self.pos as usize;
        if self.end.is_some_and(|end| at >= end) { return false; }
        let need = (at + self.seek + self.seg) * ch;
        while self.end.is_none() && self.input.len() < need {
            match self.inner.next() {
                Some(x) => self.input.push(x),
                None => self.end = Some(self.input.len() / ch),
            }
        }
        if self.input.len() < need { self.input.resize(need, 0.0); }
        let shift = if self.tail.is_empty() { 0 } else { self.best(at) };
        let start = (at + shift) * ch;
        let body = (self.seg - self.ovl) * ch;
        self.out.extend_from_slice(&self.input[start..start + body]);
        for (i, old) in self.tail.iter().enumerate() {
            let k = (i / ch) as f32 / self.ovl as f32;
            self.out[i] = old * (1.0 - k) + self.out[i] * k;
        }
        self.tail.clear();
        self.tail.extend_from_slice(&self.input[start + body..start + self.seg * ch]);
        self.pos += (self.seg - self.ovl) as f64 * self.speed;
        true
    }

    /// Сдвиг отрезка, при котором его начало больше всего похоже на прошлый хвост.
    fn best(&self, at: usize) -> usize {
        let ch = self.ch;
        let mut best = (0, f32::MIN);
        for shift in (0..self.seek).step_by(2) {
            let (mut dot, mut energy) = (0.0f32, 1e-9f32);
            for i in (0..self.ovl).step_by(2) {
                let (a, b) = (self.tail[i * ch], self.input[(at + shift + i) * ch]);
                dot += a * b;
                energy += b * b;
            }
            let score = dot / energy.sqrt();
            if score > best.1 { best = (shift, score); }
        }
        best.0
    }
}

impl<S: Source> Iterator for Stretch<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        // обычная скорость: звук идёт без обработки
        if self.speed == 1.0 { return self.inner.next(); }
        if self.read >= self.out.len() && !self.fill() { return None; }
        self.read += 1;
        Some(self.out[self.read - 1])
    }
}

impl<S: Source> Source for Stretch<S> {
    fn current_span_len(&self) -> Option<usize> { if self.speed == 1.0 { self.inner.current_span_len() } else { Some((self.seg - self.ovl) * self.ch) } }
    fn channels(&self) -> ChannelCount { self.inner.channels() }
    fn sample_rate(&self) -> SampleRate { self.inner.sample_rate() }
    fn total_duration(&self) -> Option<Duration> { self.inner.total_duration().map(|d| d.div_f64(self.speed)) }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input.clear();
        self.tail.clear();
        self.out.clear();
        (self.pos, self.end, self.read) = (0.0, None, 0);
        self.inner.try_seek(pos)
    }
}
