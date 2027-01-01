#![windows_subsystem = "windows"]

mod eq;
mod filters;
mod fx;
mod gain;
mod ab;
mod auto;
mod genres;
mod edges;
mod bulk;
mod covers;
mod custom;
mod daily;
mod devices;
mod hidden;
mod home;
mod homemix;
mod info;
mod index;
mod library;
mod lyrics;
mod loudness;
mod m3u;
mod measure;
mod matching;
mod media;
mod moved;
mod online;
mod personal;
mod palette;
mod phone;
mod plcover;
mod playback;
mod relink;
mod rows;
mod scan;
mod shell;
mod shuffle;
mod select;
mod queue;
mod sleep;
mod smart;
mod stretch;
mod views;
mod words;
mod system;
mod tags;
mod transfer;

use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use rodio::{cpal, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode, Model, VecModel};
use std::{cell::RefCell, fs::File, io::{Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, rc::Rc, sync::atomic::{AtomicBool, Ordering}, time::{Duration, SystemTime, UNIX_EPOCH}};

const PORT: u16 = 47653; // только 127.0.0.1: связь между копиями приложения

slint::include_modules!();
use playback::*;
use views::*;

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
    next: Option<Queued>, // уже добавлен в плеер для gapless
    tail: Duration,       // сколько тишины отрезано в конце текущего
    fade_out: fx::FadeOut, // затухание текущего трека
    query: String,
    offset: Duration,     // с какого места запущен текущий трек
    watch: (Duration, u8), // контроль: идёт ли позиция
    compact: bool,
    favs: Vec<PathBuf>,
    view: String,
    view_items: Vec<PathBuf>,
    mixes: Vec<home::Mix>,
    stale: Vec<PathBuf>, // «давно не слушали»: один раз за запуск
    last_album: Option<String>,
    counted: Option<PathBuf>,    // уже учтён в статистике
    lyrics: Vec<lyrics::Line>,
    lyrics_of: Option<PathBuf>,  // для какого файла загружен текст
    found_cover: Option<Vec<u8>>, // обложка из поиска, ещё не сохранена
    expanded: bool,
    tab: i32,                     // 0 «Далее», 1 текст
    upnext: Vec<usize>,           // что сейчас показано в «Далее»
    big_of: Option<PathBuf>,      // для какого файла большая обложка
    tint_of: Option<PathBuf>,     // для какого файла посчитан цвет панели
    edit_path: Option<PathBuf>,  // файл, открытый в редакторе тегов
    edit_target: Option<PathBuf>, // трек из меню для редактора, иначе текущий
    opt: system::Options,
    sound: fx::Sound,
    fading: Option<Player>, // уходящий трек при кроссфейде
    sleep: sleep::Sleep,
    ab: Option<ab::Ab>,
    smart_old: Option<String>, // какой умный плейлист сейчас в форме
    source: String, // ключ library::tracks, пусто = папка файла
    window: Option<Main>, // None, пока приложение живёт в трее
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static TICK: Timer = Timer::default();
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn save_size(s: &State) {
    let Some(w) = &s.window else { return };
    let w = w.window();
    if !w.is_maximized() && !w.is_minimized() {
        let size = w.size().to_logical(w.scale_factor());
        system::save_size(size.width, size.height);
    }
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
        w.on_lib(lib);
        w.on_sound(sound);
        w.on_save_tags(save_tags);
        w.on_bulk(bulk::action);
        w.on_backup_save(transfer::save);
        w.on_backup_load(transfer::load);
        w.on_auto_set(auto::set);
        auto::start();
        w.on_device_set(devices::set);
        w.on_device_menu_set(devices::menu);
        w.on_device_pick(devices::pick);
        w.on_personal_set(personal::set);
        w.set_hidden_count(hidden::count() as i32);
        w.set_min_len(scan::min_len() as i32);
        if scan::min_len() > 0 { scan::start(false); }
        w.on_relink(relink::start);
        w.on_select(select::action);
        w.on_source_toggle(words::toggle);
        w.on_lyrics_all(words::all);
        w.on_paste(words::manual);
        w.on_loudness_all(loudness::all);
        words::show(&w);
        w.on_playlist_export(transfer::export_playlist);
        w.on_playlist_import(transfer::import_playlist);
        w.on_backup_schedule(transfer::set_schedule);
        transfer::show_schedule(&w);
        personal::apply(&w);
        w.on_lyric_click(lyric_click);
        w.on_find_lyrics(find_lyrics);
        w.on_expand(expand);
        with(|s| { s.expanded = false; s.lyrics_of = None; s.tint_of = None; });
        w.on_find_tags(find_tags);
        w.on_pick_lyrics_dir(pick_lyrics_dir);
        w.on_option(|k| option(&k));
        w.on_open_view(|k| open_view(k.to_string()));
        w.on_play_item(play_from);
        w.on_play_key(|k| play_key(k.to_string()));
        w.on_pin(|k| pin(k.to_string()));
        w.on_act(queue::act);
        w.on_sleep(sleep::set);
        w.on_set_speed(ab::set_speed);
        w.set_gain_set(views::model(gain::values().to_vec()));
        w.set_shuffle_mode(shuffle::mode() as i32);
        w.on_ab(ab::step);
        w.on_smart(smart::action);
        w.on_group_cover(|key| group_cover(&key));
        w.on_play_group(|key| { open_view(key.to_string()); play_from(0); });
        show_sidebar(&w);
        let (mode, pick, compact) = system::load_look();
        w.global::<Th>().set_mode(mode);
        w.global::<Th>().set_pick(pick);
        w.set_compact(compact);
        with(|s| s.compact = compact);
        w.on_look_changed(save_look);
        w.on_track_info(rows::info);
        w.set_side_mini(system::read("sidebar.txt").is_some_and(|t| t.trim() == "1"));
        w.on_playlist_cover(|key| plcover::of(&key));
        w.on_track_cover(|from, id| rows::path(from, id).map_or_else(Default::default, |p| views::cached_cover(&p)));
        w.on_win(|c| shell::window(&c));
        w.on_toggle_compact(toggle_compact);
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
            if !with(|s| s.opt.tray) {
                with(|s| { save_size(s); save_session(s); });
                let _ = slint::quit_event_loop();
                return CloseRequestResponse::KeepWindowShown;
            }
            // окно уничтожаем после выхода из обработчика
            with(|s| { save_size(s); save_session(s); });
            Timer::single_shot(Duration::ZERO, || {
                drop(with(|s| s.window.take()));
                forget_covers(None);
            });
            CloseRequestResponse::HideWindow
        });
        with(|s| s.window = Some(w));
        open_view(if with(|s| s.opt.start) { "all" } else { "home" }.into());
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
    // сборка с panic = "abort": перед падением записываем причину
    std::panic::set_hook(Box::new(|info| log(&format!("сбой: {info}"))));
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
        s.sound = fx::load();
        s.opt = system::load_options();
        s.favs = library::list("favorites.txt");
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
    tray.on_tapped(|| if with(|s| s.opt.click) { toggle() } else { show() });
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
    devices::start();
    relink::start();
    transfer::start_schedule();
    slint::run_event_loop_until_quit()?;
    drop(tray);
    shutdown()
}
