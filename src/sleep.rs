//! Таймер сна: по времени или до конца трека.
use crate::*;
use std::time::Instant;

#[derive(Default)]
pub struct Sleep { at: Option<Instant>, pub(crate) track_end: bool }

impl Sleep {
    /// Подпись для нижней панели и меню; пусто, когда таймер выключен.
    pub(crate) fn label(&self) -> String {
        if self.track_end { return "сон после трека".into(); }
        self.at.map_or_else(String::new, |at| format!("сон {} мин", at.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)))
    }
}

thread_local! {
    static TIMER: Timer = Timer::default();
}

/// Минуты; 0 выключает, -1 останавливает после текущего трека.
pub(crate) fn set(minutes: i32) {
    with(|s| {
        s.sleep = Sleep { at: (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes as u64 * 60)), track_end: minutes < 0 };
        // отмена во время затухания
        if let Some((_, p)) = &s.audio { p.set_volume(gain(s.volume)); }
        // следующий трек уже в плеере: перезагружаем текущий без него
        if s.sleep.track_end && s.next.is_some() {
            if let Some(paused) = s.audio.as_ref().map(|(_, p)| p.is_paused()) {
                s.resume = Some(position(s));
                s.error = load(s).err();
                if let (true, Some((_, p))) = (paused, &s.audio) { p.pause(); }
            }
        }
    });
    TIMER.with(|t| if minutes > 0 { t.start(TimerMode::Repeated, Duration::from_millis(500), check) } else { t.stop() });
    update();
}

fn check() {
    let (expired, relabel) = with(|s| {
        let Some(at) = s.sleep.at else { return (false, false) };
        let left = at.saturating_duration_since(Instant::now()).as_secs_f32();
        if left > 0.0 {
            // последние 10 секунд громкость плавно уходит
            if left < 10.0 {
                if let Some((_, p)) = &s.audio { p.set_volume(gain(s.volume) * left / 10.0); }
            }
            let shown = s.window.as_ref().map(|w| w.get_sleep_label());
            return (false, shown.is_some_and(|l| l.as_str() != s.sleep.label()));
        }
        s.fading = None;
        if let Some((_, p)) = &s.audio {
            p.pause();
            p.set_volume(gain(s.volume));
        }
        s.sleep = Sleep::default();
        (true, false)
    });
    if expired { TIMER.with(|t| t.stop()); }
    if expired || relabel { update(); }
}

/// Трек доиграл при «до конца трека»: встаём на следующий и не запускаем его.
pub(crate) fn stop_at_end(s: &mut State) {
    s.sleep = Sleep::default();
    if let Some(i) = auto_next(s) { s.index = i; }
    // пустой плеер таймер принял бы за конец трека, поэтому убираем вывод целиком
    s.audio = None;
    s.next = None;
    s.resume = Some(Duration::ZERO);
    let Some(path) = s.files.get(s.index) else { return };
    s.total = Duration::from_secs(tags::seconds(path));
    s.info = tags::read(path);
    if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
}
