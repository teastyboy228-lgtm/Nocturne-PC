#![windows_subsystem = "windows"]

mod media;
mod system;
mod tags;

use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use rodio::{cpal, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode, Model, VecModel};
use std::{cell::RefCell, fs::File, io::{Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, rc::Rc, sync::atomic::{AtomicBool, Ordering}, time::{Duration, SystemTime, UNIX_EPOCH}};

const PORT: u16 = 47653; // только 127.0.0.1: связь между копиями приложения

slint::slint! {
    #[edition = "1.19"]
    import { VerticalBox, ListView, LineEdit, Palette } from "std-widgets.slint";

    export global Th {
        in-out property <int> mode; // 0 Nocturne, 1 чёрная, 2 светлая
        in-out property <int> pick;
        // палитра акцентов Android-версии, первым идёт исходный цвет
        out property <[color]> colors: [#8f70ff, #b69aff, #6fb6ff, #4fe3b0, #b6f05a, #ffd27a, #ff7a6b, #ff6fae, #ffffff, #2dd4bf, #4f8cff, #7c83ff, #ff9f43, #ff5c5c, #e04fd6, #ffb199, #8fa3b8];
        out property <bool> light: mode == 2;
        out property <color> accent: light ? colors[pick].darker(0.5) : colors[pick];
        out property <color> on-accent: light ? #ffffff : #14111f;
        out property <color> bg: mode == 0 ? #14111f : mode == 1 ? #000000 : #f5f3fb;
        out property <color> surface: mode == 0 ? #241f37 : mode == 1 ? #16141a : #e6e2f2;
        out property <color> selected: mode == 0 ? #393157 : mode == 1 ? #2b2733 : #d3cbef;
        out property <color> text: light ? #1c1830 : #f1eefc;
        out property <color> dim: light ? #5d5678 : #a9a2c4;
    }

    struct Row { name: string, id: int }

    component Btn inherits Rectangle {
        in property <string> text;
        in property <bool> main;
        callback clicked();
        height: 36px;
        border-radius: 8px;
        background: main ? (area.has-hover ? Th.accent.brighter(0.15) : Th.accent) : (area.has-hover ? Th.selected : Th.surface);
        Text { text: root.text; color: main ? Th.on-accent : Th.text; }
        area := TouchArea { clicked => { root.clicked(); } }
    }

    export component Main inherits Window {
        title: "Nocturne";
        icon: @image-url("icon.png");
        preferred-width: 480px;
        preferred-height: 560px;
        min-height: compact ? (look-open ? 400px : 310px) : (look-open ? 450px : 360px);
        forward-focus: keys;
        in property <[Row]> queue;
        in property <int> current-row;
        in property <bool> shuffle;
        in property <int> repeat;
        callback search(string); callback toggle-shuffle(); callback cycle-repeat();
        in property <bool> compact;
        in-out property <bool> look-open;
        callback look-toggled();
        public function scroll-current() {
            list.content-y = min(0px, max(list.visible-height - list.content-height, list.visible-height / 2 - current-row * 30px));
        }
        property <bool> light: Th.light;
        callback look-changed(); callback toggle-compact();
        init => { Palette.color-scheme = light ? ColorScheme.light : ColorScheme.dark; }
        changed light => { Palette.color-scheme = light ? ColorScheme.light : ColorScheme.dark; }
        in property <int> current;
        callback pick(int); callback nudge(int);
        changed current-row => { root.scroll-current(); }
        keys := FocusScope {
            width: 0;
            key-pressed(e) => {
                if e.text == " " { toggle(); return accept; }
                if e.text == Key.LeftArrow { nudge(-5); return accept; }
                if e.text == Key.RightArrow { nudge(5); return accept; }
                if e.text == Key.UpArrow { set-volume(volume + 0.05); return accept; }
                if e.text == Key.DownArrow { set-volume(volume - 0.05); return accept; }
                reject
            }
        }
        min-width: 360px;
        background: Th.bg;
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
                    background: Th.surface;
                    clip: true;
                    Image { width: 100%; height: 100%; source: cover; image-fit: ImageFit.cover; }
                }
                VerticalLayout {
                    alignment: center;
                    spacing: 6px;
                    Text { text: track; color: Th.text; font-size: 18px; overflow: elide; }
                    Text { text: artist; color: Th.dim; overflow: elide; }
                }
            }
            LineEdit { visible: !compact; height: compact ? 0px : 34px; placeholder-text: "Поиск в очереди"; edited(text) => { search(text); } }
            list := ListView {
                vertical-stretch: 1;
                visible: !compact;
                min-height: 0px;
                max-height: compact ? 0px : 100000px;
                for item in queue: Rectangle {
                    height: 30px;
                    border-radius: 6px;
                    background: item.id == current ? Th.selected : row.has-hover ? Th.surface : transparent;
                    Text {
                        x: 8px; width: parent.width - 16px; height: 100%;
                        vertical-alignment: center; overflow: elide;
                        text: item.name;
                        color: item.id == current ? Th.text : Th.dim;
                    }
                    row := TouchArea { clicked => { keys.focus(); pick(item.id); } }
                }
            }
            Rectangle {
                height: 18px;
                Rectangle {
                    height: 4px;
                    background: Th.selected;
                    Rectangle { x: 0; width: parent.width * progress; background: Th.accent; }
                }
                TouchArea {
                    mouse-cursor: pointer;
                    clicked => { seek(self.mouse-x / self.width); }
                }
            }
            HorizontalLayout {
                spacing: 10px;
                Text { text: time; color: Th.dim; horizontal-stretch: 1; }
                Text { text: "Громкость " + round(volume * 100) + "%"; color: Th.dim; }
                Rectangle {
                    width: 120px; height: 18px;
                    Rectangle {
                        height: 4px;
                        background: Th.selected;
                        Rectangle { x: 0; width: parent.width * volume; background: Th.accent; }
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
                Btn { text: "Перемешать"; main: shuffle; clicked => { toggle-shuffle(); } }
                Btn { text: repeat == 0 ? "Повтор: нет" : repeat == 1 ? "Повтор: очередь" : "Повтор: трек"; main: repeat != 0; clicked => { cycle-repeat(); } }
                Btn { text: "Компактно"; main: compact; clicked => { toggle-compact(); } }
                Btn { text: "Вид"; main: look-open; clicked => { look-open = !look-open; look-toggled(); } }
            }
            if look-open: HorizontalLayout {
                spacing: 8px;
                for name[i] in ["Nocturne", "Чёрная", "Светлая"]: Btn { text: name; main: Th.mode == i; clicked => { Th.mode = i; look-changed(); } }
            }
            if look-open: HorizontalLayout {
                spacing: 4px;
                alignment: center;
                for c[i] in Th.colors: Rectangle {
                    width: 22px; height: 22px; border-radius: 11px;
                    background: c;
                    border-width: Th.pick == i ? 3px : 1px;
                    border-color: Th.text;
                    TouchArea { clicked => { Th.pick = i; look-changed(); } }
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
        in property <bool> autostart;
        callback toggle-autostart();
        clicked => { show(); }
        Menu {
            MenuItem { title: "Открыть окно"; activated => { show(); } }
            MenuItem { title: "Играть / пауза"; activated => { toggle(); } }
            MenuItem { title: "Следующий трек"; activated => { next(); } }
            MenuItem { title: "Сделать плеером по умолчанию"; activated => { register(); } }
            MenuItem { title: "Запускать вместе с Windows"; checkable: true; checked: autostart; activated => { toggle-autostart(); } }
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
    resume: Option<Duration>, // позиция из прошлого запуска
    order: Vec<usize>,        // порядок проигрывания
    shuffle: bool,
    repeat: u8,               // 0 нет, 1 очередь, 2 трек
    next: Option<(usize, Duration)>, // уже добавлен в плеер для gapless
    query: String,
    offset: Duration,     // с какого места запущен текущий трек
    watch: (Duration, u8), // контроль: идёт ли позиция
    compact: bool,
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
    open_queue(path);
    start();
}

fn open_queue(path: PathBuf) {
    let mut files: Vec<PathBuf> = path
        .parent()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_audio(p))
        .collect();
    files.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let index = files.iter().position(|p| p.file_name() == path.file_name());
    with(|s| {
        s.index = index.unwrap_or(0);
        s.files = if index.is_some() { files } else { vec![path] };
        s.resume = None;
        reorder(s);
        if let Some(w) = &s.window { fill_queue(s, w); }
    });
}

fn load(s: &mut State) -> Result<(), String> {
    let Some(path) = s.files.get(s.index) else { return Ok(()) };
    if s.audio.is_none() {
        let sink = DeviceSinkBuilder::from_default_device()
            .and_then(|b| b.with_error_callback(|e: cpal::Error| {
                log(&format!("вывод: {:?} {e}", e.kind()));
                if matches!(e.kind(), cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable) {
                    DEVICE_LOST.store(true, Ordering::Relaxed);
                }
            }).open_stream())
            .map_err(|e| format!("Нет устройства вывода: {e}"))?;
        let player = Player::connect_new(sink.mixer());
        s.audio = Some((sink, player));
    }
    let audio = s.audio.as_mut().unwrap();
    audio.1 = Player::connect_new(audio.0.mixer());
    let player = &audio.1;
    player.set_volume(gain(s.volume));
    s.next = None;
    s.offset = Duration::ZERO;
    s.watch = Default::default();
    let file = File::open(path).map_err(|e| format!("Не открывается файл: {e}"))?;
    let mut source = Decoder::try_from(file).map_err(|e| format!("Не декодируется: {e}"))?;
    s.total = source.total_duration().unwrap_or_default();
    if let Some(at) = s.resume.take() {
        if source.try_seek(at).is_ok() { s.offset = at; }
    }
    player.append(source);
    player.play();
    s.info = tags::read(path);
    if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
    Ok(())
}

fn start() {
    with(|s| {
        s.error = load(s).err();
        save_session(s);
    });
    update();
}

const EXT: [&str; 5] = ["mp3", "flac", "m4a", "ogg", "wav"];
static DEVICE_LOST: AtomicBool = AtomicBool::new(false);

fn is_audio(p: &Path) -> bool {
    p.extension().is_some_and(|x| EXT.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Порядок проигрывания; при перемешивании текущий трек встаёт первым.
fn reorder(s: &mut State) {
    s.order = (0..s.files.len()).collect();
    if !s.shuffle || s.order.len() < 2 { return; }
    let mut r = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    for i in (1..s.order.len()).rev() {
        r ^= r << 13; r ^= r >> 7; r ^= r << 17;
        s.order.swap(i, (r % (i as u64 + 1)) as usize);
    }
    if let Some(at) = s.order.iter().position(|&i| i == s.index) { s.order.swap(0, at); }
}

fn neighbor(s: &State, delta: isize) -> Option<usize> {
    let at = s.order.iter().position(|&i| i == s.index)? as isize + delta;
    let len = s.order.len() as isize;
    if s.repeat == 1 { return s.order.get(at.rem_euclid(len) as usize).copied(); }
    s.order.get(usize::try_from(at).ok()?).copied()
}

fn auto_next(s: &State) -> Option<usize> {
    if s.repeat == 2 { Some(s.index) } else { neighbor(s, 1) }
}

fn step(delta: isize) {
    let moved = with(|s| {
        let i = neighbor(s, delta);
        if let Some(i) = i { s.index = i; s.resume = None; }
        i.is_some()
    });
    if moved { start(); }
}

/// За 5 секунд до конца ставит следующий трек в плеер, затем отмечает переход.
fn gapless(s: &mut State) {
    let Some((_, player)) = &s.audio else { return };
    if let Some((i, total)) = s.next {
        if player.len() < 2 {
            s.next = None;
            s.index = i;
            s.total = total;
            s.offset = Duration::ZERO;
            s.info = tags::read(&s.files[i]);
            if let Some(w) = &s.window { w.set_cover(tags::cover(&s.files[i])); }
            save_session(s);
        }
    } else if player.len() == 1 && !s.total.is_zero() && s.total.saturating_sub(s.offset + player.get_pos()) < Duration::from_secs(5) {
        let Some(i) = auto_next(s) else { return };
        let Some(source) = File::open(&s.files[i]).ok().and_then(|f| Decoder::try_from(f).ok()) else { return };
        s.next = Some((i, source.total_duration().unwrap_or_default()));
        player.append(source);
    }
}

/// Устройство пропало: бросаем старый вывод и через секунду открываем новый.
fn reopen() {
    with(|s| {
        s.resume = Some(position(s));
        s.next = None;
        if let Some((sink, player)) = s.audio.take() {
            drop(player);
            // закрытие мёртвого потока может зависнуть, поэтому не в потоке интерфейса
            std::thread::spawn(move || drop(sink));
        }
    });
    update();
    Timer::single_shot(Duration::from_secs(1), start);
}

/// Позиция стоит 2 секунды при воспроизведении: поток мёртв, даже если ошибки не было.
fn stalled(s: &mut State) -> bool {
    if !is_playing(s) { return false; }
    let pos = position(s);
    s.watch = if pos == s.watch.0 { (pos, s.watch.1.saturating_add(1)) } else { (pos, 0) };
    s.watch.1 >= 4
}

fn save_look() {
    with(|s| {
        let Some(w) = &s.window else { return };
        let th = w.global::<Th>();
        system::save_look(th.get_mode(), th.get_pick(), s.compact);
    });
}

fn compact_height(w: &Main) -> f32 {
    if w.get_look_open() { 400.0 } else { 310.0 }
}

fn set_height(w: &Main, height: f32) {
    let win = w.window();
    let width = win.size().to_logical(win.scale_factor()).width;
    win.set_maximized(false);
    win.set_size(slint::LogicalSize::new(width, height));
}

fn toggle_compact() {
    with(|s| {
        s.compact = !s.compact;
        let Some(w) = &s.window else { return };
        w.set_compact(s.compact);
        set_height(w, if s.compact { compact_height(w) } else { 560.0 });
    });
    // прокрутка после того, как очередь получит новую высоту
    Timer::single_shot(Duration::from_millis(100), || with(|s| {
        if let Some(w) = &s.window { w.invoke_scroll_current(); }
    }));
    save_look();
}

fn toggle_shuffle() {
    with(|s| { s.shuffle = !s.shuffle; reorder(s); system::save_mode(s.shuffle, s.repeat); });
    update();
}

fn cycle_repeat() {
    with(|s| { s.repeat = (s.repeat + 1) % 3; system::save_mode(s.shuffle, s.repeat); });
    update();
}

fn search(query: slint::SharedString) {
    with(|s| {
        s.query = query.to_lowercase();
        if let Some(w) = &s.window { fill_queue(s, w); }
    });
    update();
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
        if !playing { save_session(s); }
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
        let pos = position(s);
        w.set_current(s.index as i32);
        w.set_current_row(w.get_queue().iter().position(|r| r.id == s.index as i32).map_or(0, |i| i as i32));
        w.set_shuffle(s.shuffle);
        w.set_repeat(s.repeat as i32);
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
        if s.total.is_zero() { return; }
        let paused = s.audio.as_ref().map(|(_, p)| p.is_paused() || p.empty());
        s.resume = Some(s.total.mul_f32(x.clamp(0.0, 0.99)));
        // не загружен (после перезапуска): только запоминаем позицию
        let Some(paused) = paused else { return };
        s.error = load(s).err();
        if let (true, Some((_, p))) = (paused, &s.audio) { p.pause(); }
    });
    update();
}

fn position(s: &State) -> Duration {
    s.resume.unwrap_or_else(|| s.audio.as_ref().map_or(Duration::ZERO, |(_, p)| s.offset + p.get_pos()))
}

fn fill_queue(s: &State, w: &Main) {
    let rows: Vec<Row> = s.files.iter().enumerate()
        .filter_map(|(id, p)| {
            let name = p.file_stem().unwrap_or_default().to_string_lossy();
            name.to_lowercase().contains(&s.query).then(|| Row { name: name.as_ref().into(), id: id as i32 })
        })
        .collect();
    w.set_queue(Rc::new(VecModel::from(rows)).into());
}

fn save_session(s: &State) {
    if let Some(path) = s.files.get(s.index) { system::save_session(path, position(s)); }
}

fn save_size(s: &State) {
    let Some(w) = &s.window else { return };
    let w = w.window();
    if !w.is_maximized() && !w.is_minimized() {
        let size = w.size().to_logical(w.scale_factor());
        system::save_size(size.width, size.height);
    }
}

fn play(index: i32) {
    with(|s| { s.index = index.max(0) as usize; s.resume = None; });
    start();
}

fn nudge(secs: i32) {
    let x = with(|s| (!s.total.is_zero()).then(|| (position(s).as_secs_f32() + secs as f32) / s.total.as_secs_f32()));
    if let Some(x) = x { seek(x); }
}

/// Показывает прошлый трек, не открывая аудиоустройство и не играя.
fn restore() {
    let Some((path, at)) = system::load_session() else { return };
    let total = File::open(&path).ok().and_then(|f| Decoder::try_from(f).ok()).and_then(|d| d.total_duration());
    let Some(total) = total else { return };
    open_queue(path);
    with(|s| {
        s.total = total;
        s.resume = Some(at);
        if let Some(path) = s.files.get(s.index) {
            s.info = tags::read(path);
            if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
        }
    });
    update();
}

fn tick() {
    with(|s| if position(s).as_secs() % 10 == 0 { save_session(s) });
    if DEVICE_LOST.swap(false, Ordering::Relaxed) | with(stalled) { return reopen(); }
    with(gapless);
    // пустой плеер: переход не был подготовлен или очередь кончилась
    let next = with(|s| s.audio.as_ref().filter(|(_, p)| p.empty()).and_then(|_| auto_next(s)));
    if let Some(i) = next { play(i as i32); }
    update();
}

fn show() {
    if with(|s| s.window.is_none()) {
        let Ok(w) = Main::new() else { return };
        w.on_open(|| {
            if let Some(p) = rfd::FileDialog::new().add_filter("Музыка", &EXT).pick_file() { open(p); }
        });
        w.on_prev(|| step(-1));
        w.on_next(|| step(1));
        w.on_toggle(toggle);
        w.on_seek(seek);
        w.on_pick(play);
        w.on_search(search);
        let (mode, pick, compact) = system::load_look();
        w.global::<Th>().set_mode(mode);
        w.global::<Th>().set_pick(pick);
        w.set_compact(compact);
        with(|s| s.compact = compact);
        w.on_look_changed(save_look);
        w.on_toggle_compact(toggle_compact);
        w.on_look_toggled(|| with(|s| if s.compact { if let Some(w) = &s.window { set_height(w, compact_height(w)); } }));
        w.on_toggle_shuffle(toggle_shuffle);
        w.on_cycle_repeat(cycle_repeat);
        with(|s| s.query.clear());
        w.on_nudge(nudge);
        if let Some((width, height)) = system::load_size() {
            w.window().set_size(slint::LogicalSize::new(width, height));
        }
        with(|s| fill_queue(s, &w));
        w.on_set_volume(set_volume);
        with(|s| if let Some(path) = s.files.get(s.index) { w.set_cover(tags::cover(path)); });
        w.window().on_winit_window_event(|_, event| {
            if let WindowEvent::DroppedFile(path) = event {
                if is_audio(path) {
                    let path = path.clone();
                    Timer::single_shot(Duration::ZERO, move || open(path));
                }
            }
            EventResult::Propagate
        });
        w.window().on_close_requested(|| {
            // окно уничтожаем после выхода из обработчика
            with(|s| { save_size(s); save_session(s); });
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

/// Ошибки звука: %TEMP%\nocturne-pc.log
fn log(line: &str) {
    if let Ok(mut f) = File::options().create(true).append(true).open(std::env::temp_dir().join("nocturne-pc.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Порядок важен: окно закрываем сами, а звук и SMTC не разрушаем вовсе.
/// Их освобождение в деструкторах при выходе из процесса может зависнуть;
/// Windows заберёт эти ресурсы вместе с процессом.
fn shutdown() -> ! {
    TICK.with(|t| t.stop());
    let (window, audio) = with(|s| (s.window.take(), s.audio.take()));
    if let Some((sink, player)) = audio {
        player.pause();
        std::mem::forget((sink, player));
    }
    if let Some(w) = window {
        let _ = w.hide();
        drop(w);
    }
    media::shutdown();
    std::process::exit(0)
}

fn main() -> Result<(), slint::PlatformError> {
    let arg = std::env::args_os().skip(1).find(|a| a != "--tray").map(|a| std::path::absolute(&a).unwrap_or_else(|_| a.into()));
    let listener = TcpListener::bind(("127.0.0.1", PORT));
    if listener.is_err() {
        // уже запущено: передаём файл той копии и выходим
        if std::env::args_os().any(|a| a == "--tray") { return Ok(()); }
        if let Ok(mut c) = TcpStream::connect(("127.0.0.1", PORT)) {
            let text = arg.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            system::allow_foreground();
            if c.write_all(text.as_bytes()).is_ok() {
                return Ok(());
            }
        }
    }
    with(|s| {
        s.volume = system::load_volume();
        (s.shuffle, s.repeat) = system::load_mode();
    });
    // автозапуск: только значок в трее, окно не создаётся
    let hidden = std::env::args_os().any(|a| a == "--tray");
    if !hidden { show(); }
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
    tray.set_autostart(system::autostart());
    let weak = tray.as_weak();
    tray.on_toggle_autostart(move || {
        system::set_autostart(!system::autostart());
        if let Some(t) = weak.upgrade() { t.set_autostart(system::autostart()); }
    });
    tray.on_quit(|| {
        with(|s| { save_size(s); save_session(s); }); let _ = slint::quit_event_loop(); });
    tray.show()?;
    match arg {
        Some(path) => open(path),
        None => restore(),
    }
    slint::run_event_loop_until_quit()?;
    drop(tray);
    shutdown()
}
