//! Замер громкости по EBU R128.
use ebur128::{EbuR128, Mode};
use rodio::{Decoder, Source};
use std::{fs::File, path::Path};

/// Уровень, к которому подтягивает ReplayGain 2.
const TARGET: f64 = -18.0;

/// Усиление (множитель) по громкости и пику: не громче чем вдвое и без клиппинга.
pub fn gain(lufs: f64, peak: f64) -> Option<f32> {
    if !lufs.is_finite() { return None; }
    let wanted = 10f64.powf((TARGET - lufs) / 20.0).min(2.0);
    Some(if peak > 0.0 { wanted.min((1.0 / peak).max(0.1)) } else { wanted } as f32)
}

pub fn file(path: &Path) -> Option<f32> {
    let mut source = Decoder::try_from(File::open(path).ok()?).ok()?;
    let (channels, rate) = (source.channels().get() as u32, source.sample_rate().get());
    let mut meter = EbuR128::new(channels, rate, Mode::I | Mode::SAMPLE_PEAK).ok()?;
    let block = rate as usize * channels as usize;
    let mut buffer = Vec::with_capacity(block);
    loop {
        buffer.clear();
        buffer.extend(source.by_ref().take(block));
        // неполный кадр в конце повреждённого файла отбрасываем
        let whole = buffer.len() - buffer.len() % channels as usize;
        if whole == 0 { break; }
        meter.add_frames_f32(&buffer[..whole]).ok()?;
    }
    let peak = (0..channels).filter_map(|c| meter.sample_peak(c).ok()).fold(0.0, f64::max);
    gain(meter.loudness_global().ok()?, peak)
}
