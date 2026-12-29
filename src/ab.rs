//! Повтор отрезка A–B и скорость воспроизведения.
use crate::*;

#[derive(Clone)]
pub struct Ab { path: PathBuf, pub(crate) a: Duration, pub(crate) b: Option<Duration> }

thread_local! {
    static TIMER: Timer = Timer::default();
}

/// Метки, если они поставлены на играющем треке.
pub(crate) fn marks(s: &State) -> Option<&Ab> {
    s.ab.as_ref().filter(|m| s.files.get(s.index) == Some(&m.path))
}

pub(crate) fn looping(s: &State) -> bool { marks(s).is_some_and(|m| m.b.is_some()) }

pub(crate) fn label(s: &State) -> String {
    let time = |d: Duration| format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60);
    match marks(s) {
        Some(Ab { a, b: Some(b), .. }) => format!("повтор {}–{}", time(*a), time(*b)),
        Some(m) => format!("A = {}", time(m.a)),
        None => String::new(),
    }
}

/// Первое нажатие ставит A, второе B и запускает повтор, третье выключает.
pub(crate) fn step() {
    with(|s| {
        let Some(path) = s.files.get(s.index).cloned() else { return };
        if s.total.is_zero() { return; }
        let now = position(s);
        match marks(s).map(|m| (m.a, m.b)) {
            None => s.ab = Some(Ab { path, a: now, b: None }),
            Some((a, None)) => {
                let b = now.min(s.total.saturating_sub(Duration::from_millis(300)));
                // слишком короткий отрезок не принимаем
                if b < a + Duration::from_secs(1) { return; }
                s.ab = Some(Ab { path, a, b: Some(b) });
                jump(s, a);
            }
            Some(_) => s.ab = None,
        }
    });
    let run = with(|s| looping(s));
    TIMER.with(|t| if run { t.start(TimerMode::Repeated, Duration::from_millis(50), check) } else { t.stop() });
    update();
}

/// Переход на позицию с сохранением паузы.
fn jump(s: &mut State, to: Duration) {
    let Some(paused) = s.audio.as_ref().map(|(_, p)| p.is_paused()) else { return };
    s.resume = Some(to);
    s.fading = None;
    s.error = load(s).err();
    if let (true, Some((_, p))) = (paused, &s.audio) { p.pause(); }
}

fn check() {
    let stop = with(|s| {
        let Some((a, Some(b))) = marks(s).map(|m| (m.a, m.b)) else {
            // трек сменился: метки больше не нужны
            s.ab = None;
            return true;
        };
        let ended = s.audio.as_ref().is_some_and(|(_, p)| !p.is_paused() && (p.empty() || position(s) >= b));
        if ended { jump(s, a); }
        false
    });
    if stop {
        TIMER.with(|t| t.stop());
        update();
    }
}

/// Скорость в процентах; тон не меняется.
pub(crate) fn set_speed(percent: i32) {
    with(|s| {
        // позицию считаем ещё по старой скорости
        let at = position(s);
        s.sound.speed = percent.clamp(50, 200);
        fx::save(s.sound);
        if s.audio.as_ref().is_some_and(|(_, p)| !p.empty()) { jump(s, at); }
    });
    update();
}
