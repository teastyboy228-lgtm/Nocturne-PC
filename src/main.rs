#![windows_subsystem = "windows"]

mod media;
mod system;
mod tags;

use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use std::{cell::RefCell, fs::File, io::{Read, Write}, net::{TcpListener, TcpStream}, path::PathBuf, time::Duration};

const PORT: u16 = 47653; // только 127.0.0.1: связь между копиями приложения

slint::slint! {
    #[edition = "1.19"]
    import { VerticalBox } from "std-widgets.slint";

    component Btn inherits Rectangle {
        in property <string> text;
        in property <bool> main;
        callback clicked();
        height: 36px;
        border-radius: 8px;
        background: main ? (area.has-hover ? #a48bff : #8f70ff) : (area.has-hover ? #393157 : #241f37);
        Text { text: root.text; color: main ? #14111f : #f1eefc; }
        area := TouchArea { clicked => { root.clicked(); } }
    }

    export component Main inherits Window {
        title: "Nocturne";
        icon: @image-url("icon.png");
        preferred-width: 420px;
        preferred-height: 240px;
        min-width: 360px;
        background: #14111f;
        in property <string> track: "Файл не выбран";
        in property <string> artist;
        in property <image> cover;
        in property <float> volume;
        callback set-volume(float);
        in property <string> time;
        in property <float> progress;
        in property <bool> playing;
        callback open(); callback prev(); callback toggle(); callback next(); callback seek(float);
        VerticalBox {
            padding: 16px;
            spacing: 12px;
            HorizontalLayout {
                spacing: 14px;
                Rectangle {
                    width: 96px; height: 96px;
                    border-radius: 8px;
                    background: #241f37;
                    clip: true;
                    Image { width: 100%; height: 100%; source: cover; image-fit: ImageFit.cover; }
                }
                VerticalLayout {
                    alignment: center;
                    spacing: 6px;
                    Text { text: track; color: #f1eefc; font-size: 18px; overflow: elide; }
                    Text { text: artist; color: #a9a2c4; overflow: elide; }
                }
            }
            Rectangle { vertical-stretch: 1; }
            Rectangle {
                height: 18px;
                Rectangle {
                    height: 4px;
                    background: #2c2642;
                    Rectangle { x: 0; width: parent.width * progress; background: #8f70ff; }
                }
                TouchArea {
                    mouse-cursor: pointer;
                    clicked => { seek(self.mouse-x / self.width); }
                }
            }
            HorizontalLayout {
                spacing: 10px;
                Text { text: time; color: #a9a2c4; horizontal-stretch: 1; }
                Text { text: "Громкость " + round(volume * 100) + "%"; color: #a9a2c4; }
                Rectangle {
                    width: 120px; height: 18px;
                    Rectangle {
                        height: 4px;
                        background: #2c2642;
                        Rectangle { x: 0; width: parent.width * volume; background: #8f70ff; }
                    }
                    vol := TouchArea {
                        mouse-cursor: pointer;
                        clicked => { set-volume(self.mouse-x / self.width); }
                        moved => { if self.pressed { set-volume(self.mouse-x / self.width); } }
                    }
                }
            }
            HorizontalLayout {
                spacing: 8px;
                Btn { text: "Открыть"; clicked => { open(); } }
                Btn { text: "Назад"; clicked => { prev(); } }
                Btn { text: playing ? "Пауза" : "Играть"; main: true; clicked => { toggle(); } }
                Btn { text: "Далее"; clicked => { next(); } }
            }
        }
    }

    export component Tray inherits SystemTrayIcon {
        icon: @image-url("icon.png");
        tooltip: "Nocturne";
        callback show(); callback toggle(); callback next(); callback register(); callback quit();
        clicked => { show(); }
        Menu {
            MenuItem { title: "Открыть окно"; activated => { show(); } }
            MenuItem { title: "Играть / пауза"; activated => { toggle(); } }
            MenuItem { title: "Следующий трек"; activated => { next(); } }
            MenuItem { title: "Сделать плеером для mp3"; activated => { register(); } }
            MenuItem { title: "Выход"; activated => { quit(); } }
        }
    }
}

#[derive(Default)]
struct State {
    audio: Option<(MixerDeviceSink, Player)>,
    files: Vec<PathBuf>,
    index: usize,
    total: Duration,
    error: Option<String>,
    info: tags::Info,
    volume: f32,
    window: Option<Main>, // None, пока приложение живёт в трее
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static TICK: Timer = Timer::default();
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Файл из командной строки или диалога: очередь = все mp3 из той же папки.
fn open(path: PathBuf) {
    let mut files: Vec<PathBuf> = path
        .parent()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp3")))
        .collect();
    files.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let index = files.iter().position(|p| p.file_name() == path.file_name());
    with(|s| {
        s.index = index.unwrap_or(0);
        s.files = if index.is_some() { files } else { vec![path] };
    });
    start();
}

fn load(s: &mut State) -> Result<(), String> {
    let Some(path) = s.files.get(s.index) else { return Ok(()) };
    if s.audio.is_none() {
        let sink = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("Нет устройства вывода: {e}"))?;
        let player = Player::connect_new(sink.mixer());
        player.set_volume(gain(s.volume));
        s.audio = Some((sink, player));
    }
    let player = &s.audio.as_ref().unwrap().1;
    player.clear();
    let file = File::open(path).map_err(|e| format!("Не открывается файл: {e}"))?;
    let source = Decoder::try_from(file).map_err(|e| format!("Не декодируется: {e}"))?;
    s.total = source.total_duration().unwrap_or_default();
    player.append(source);
    player.play();
    s.info = tags::read(path);
    if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
    Ok(())
}

fn start() {
    with(|s| s.error = load(s).err());
    update();
}

fn step(delta: isize) {
    let moved = with(|s| {
        let i = s.index.checked_add_signed(delta).filter(|&i| i < s.files.len());
        if let Some(i) = i { s.index = i; }
        i.is_some()
    });
    if moved { start(); }
}

fn toggle() {
    let restart = with(|s| match &s.audio {
        Some((_, p)) if !p.empty() => {
            if p.is_paused() { p.play() } else { p.pause() }
            false
        }
        _ => true,
    });
    if restart { start() } else { update() }
}

fn is_playing(s: &State) -> bool {
    s.audio.as_ref().is_some_and(|(_, p)| !p.is_paused() && !p.empty())
}

/// Обновляет окно и включает таймер только на время воспроизведения.
fn update() {
    let playing = with(|s| is_playing(s));
    TICK.with(|t| {
        if !playing {
            t.stop();
        } else if !t.running() {
            t.start(TimerMode::Repeated, Duration::from_millis(500), tick);
        }
    });
    with(|s| {
        let loaded = !s.info.title.is_empty();
        let full = if s.info.artist.is_empty() { s.info.title.clone() } else { format!("{} — {}", s.info.artist, s.info.title) };
        media::publish(loaded.then_some(full.as_str()), playing);
        let name = loaded.then(|| s.info.title.clone());
        w_refresh(s, name, playing);
    });
}

fn w_refresh(s: &State, name: Option<String>, playing: bool) {
        let Some(w) = &s.window else { return };
        w.set_artist(s.info.artist.as_str().into());
        w.set_volume(s.volume);
        let pos = s.audio.as_ref().map_or(Duration::ZERO, |(_, p)| p.get_pos());
        let mmss = |d: Duration| format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60);
        w.set_track(s.error.clone().or(name).unwrap_or_else(|| "Файл не выбран".into()).into());
        w.set_time(format!("{} / {}", mmss(pos), mmss(s.total)).into());
        w.set_progress(if s.total.is_zero() { 0.0 } else { (pos.as_secs_f32() / s.total.as_secs_f32()).min(1.0) });
        w.set_playing(playing);
}

/// Квадратичная шкала: на слух ровнее линейной.
fn gain(v: f32) -> f32 { v * v }

fn set_volume(v: f32) {
    with(|s| {
        s.volume = v.clamp(0.0, 1.0);
        if let Some((_, p)) = &s.audio { p.set_volume(gain(s.volume)); }
        system::save_volume(s.volume);
    });
    update();
}

fn seek(x: f32) {
    with(|s| {
        if let Some((_, p)) = &s.audio {
            let to = s.total.mul_f32(x.clamp(0.0, 0.99));
            if let Err(e) = p.try_seek(to) { s.error = Some(format!("Перемотка не удалась: {e}")); }
        }
    });
    update();
}

fn tick() {
    let ended = with(|s| s.audio.as_ref().is_some_and(|(_, p)| p.empty()));
    if ended { step(1); }
    update();
}

fn show() {
    if with(|s| s.window.is_none()) {
        let Ok(w) = Main::new() else { return };
        w.on_open(|| {
            if let Some(p) = rfd::FileDialog::new().add_filter("MP3", &["mp3"]).pick_file() { open(p); }
        });
        w.on_prev(|| step(-1));
        w.on_next(|| step(1));
        w.on_toggle(toggle);
        w.on_seek(seek);
        w.on_set_volume(set_volume);
        with(|s| if let Some(path) = s.files.get(s.index) { w.set_cover(tags::cover(path)); });
        w.window().on_winit_window_event(|_, event| {
            if let WindowEvent::DroppedFile(path) = event {
                if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp3")) {
                    let path = path.clone();
                    Timer::single_shot(Duration::ZERO, move || open(path));
                }
            }
            EventResult::Propagate
        });
        w.window().on_close_requested(|| {
            // окно уничтожаем после выхода из обработчика
            Timer::single_shot(Duration::ZERO, || drop(with(|s| s.window.take())));
            CloseRequestResponse::HideWindow
        });
        with(|s| s.window = Some(w));
    }
    with(|s| s.window.as_ref().map(|w| {
        let _ = w.show();
        w.window().with_winit_window(|w| { w.set_minimized(false); w.focus_window(); });
    }));
    update();
}

fn main() -> Result<(), slint::PlatformError> {
    let arg = std::env::args_os().nth(1).map(|a| std::path::absolute(&a).unwrap_or_else(|_| a.into()));
    let listener = TcpListener::bind(("127.0.0.1", PORT));
    if listener.is_err() {
        // уже запущено: передаём файл той копии и выходим
        if let Ok(mut c) = TcpStream::connect(("127.0.0.1", PORT)) {
            let text = arg.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            system::allow_foreground();
            if c.write_all(text.as_bytes()).is_ok() {
                return Ok(());
            }
        }
    }
    with(|s| s.volume = system::load_volume());
    show();
    if let Ok(listener) = listener {
        std::thread::spawn(move || {
            for mut c in listener.incoming().flatten() {
                let mut text = String::new();
                let _ = c.set_read_timeout(Some(Duration::from_secs(1)));
                if (&mut c).take(4096).read_to_string(&mut text).is_err() { continue; }
                let _ = slint::invoke_from_event_loop(move || {
                    show();
                    if !text.is_empty() { open(text.into()); }
                });
            }
        });
    }
    media::init(|key| {
        let _ = slint::invoke_from_event_loop(move || match key {
            media::Key::Toggle => toggle(),
            media::Key::Next => step(1),
            media::Key::Prev => step(-1),
        });
    });
    let tray = Tray::new()?;
    tray.on_show(show);
    tray.on_toggle(toggle);
    tray.on_next(|| step(1));
    tray.on_register(system::register);
    tray.on_quit(|| { let _ = slint::quit_event_loop(); });
    tray.show()?;
    if let Some(path) = arg { open(path); }
    slint::run_event_loop_until_quit()
}
