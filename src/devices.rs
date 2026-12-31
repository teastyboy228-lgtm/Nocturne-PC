//! Переход на новое устройство вывода и отдельные эквалайзер и громкость для каждого.
use crate::*;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use std::cell::RefCell;

thread_local! { static CURRENT: RefCell<Option<String>> = RefCell::default(); }

fn enabled() -> bool { system::read("device_profiles.txt").is_some_and(|t| t.trim() == "1") }

/// Строки «эквалайзер громкость<таб>устройство».
fn profiles() -> Vec<(String, i32, f32)> {
    system::read("devices.txt").unwrap_or_default().lines().filter_map(|l| {
        let (values, name) = l.split_once('\t')?;
        let (eq, volume) = values.split_once(' ')?;
        Some((name.into(), eq.parse::<i32>().ok()?.clamp(0, 4), volume.parse::<f32>().ok()?.clamp(0.0, 1.0)))
    }).collect()
}

/// Запоминает текущие настройки за устройством.
fn remember(name: &str) {
    let (eq, volume) = with(|s| (s.sound.eq, s.volume));
    let mut all = profiles();
    match all.iter_mut().find(|p| p.0 == name) {
        Some(p) if p.1 == eq && (p.2 - volume).abs() < 0.001 => return,
        Some(p) => (p.1, p.2) = (eq, volume),
        None => all.push((name.into(), eq, volume)),
    }
    system::write("devices.txt", all.iter().map(|p| format!("{} {}\t{}\n", p.1, p.2, p.0)).collect());
}

/// Ставит сохранённые настройки устройства; true, если эквалайзер изменился.
fn apply(name: &str) -> bool {
    let Some((_, eq, volume)) = profiles().into_iter().find(|p| p.0 == name) else { return false };
    with(|s| {
        let changed = s.sound.eq != eq;
        s.sound.eq = eq;
        s.volume = volume;
        fx::save(s.sound);
        system::save_volume(volume);
        if let Some((_, player)) = &s.audio { player.set_volume(gain(volume)); }
        changed
    })
}

pub fn show() {
    let name = CURRENT.with_borrow(|c| c.clone()).unwrap_or_default();
    with(|s| if let Some(w) = &s.window {
        w.set_device_profiles(enabled());
        w.set_device_name(name.into());
    });
}

pub fn set(on: bool) {
    system::write("device_profiles.txt", (on as i32).to_string());
    if on {
        if let Some(name) = CURRENT.with_borrow(|c| c.clone()) { if apply(&name) { reload(); } }
    }
    show();
    update();
}

/// Перезагружает трек с того же места, чтобы применить эквалайзер.
fn reload() {
    let eq = with(|s| s.sound.eq);
    sound("eq".into(), eq);
}

fn name(device: &rodio::cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

fn outputs() -> Vec<rodio::cpal::Device> {
    rodio::cpal::default_host().output_devices().map(|d| d.collect()).unwrap_or_default()
}

/// Выбранное в меню устройство, если оно подключено. None: играть на устройство по умолчанию.
pub fn chosen() -> Option<rodio::cpal::Device> {
    let wanted = system::read("output.txt").filter(|t| !t.is_empty())?;
    outputs().into_iter().find(|d| name(d).as_ref() == Some(&wanted))
}

/// Имя устройства, на котором сейчас должно играть.
fn effective() -> Option<String> {
    chosen().or_else(|| rodio::cpal::default_host().default_output_device()).and_then(|d| name(&d))
}

/// Первая строка меню — «по умолчанию», дальше все выходы.
pub fn menu(open: bool) {
    let wanted = system::read("output.txt").unwrap_or_default();
    let names: Vec<String> = outputs().iter().filter_map(name).collect();
    let pick = |title: &str, on: bool| Pick { name: title.into(), note: "".into(), on };
    let mut rows = vec![pick("По умолчанию в Windows", !names.contains(&wanted))];
    rows.extend(names.iter().map(|n| pick(n, *n == wanted)));
    with(|s| {
        let Some(w) = &s.window else { return };
        let height = 128.0 + if open { 46.0 + 36.0 * rows.len().min(6) as f32 } else { 0.0 };
        w.set_devices(model(rows));
        w.set_device_menu(open);
        // в мини-режиме окно растёт, чтобы список поместился
        if s.compact {
            let width = w.window().size().to_logical(w.window().scale_factor()).width;
            Timer::single_shot(Duration::from_millis(30), move || with(|s| if let Some(w) = &s.window { set_size(w, width, height) }));
        }
    });
}

pub fn pick(index: i32) {
    let names: Vec<String> = outputs().iter().filter_map(name).collect();
    let wanted = usize::try_from(index - 1).ok().and_then(|i| names.get(i).cloned()).unwrap_or_default();
    system::write("output.txt", wanted);
    menu(false);
    if let Some(name) = effective() { seen(name); }
}

/// Вызывается, когда известно имя устройства для вывода.
fn seen(name: String) {
    let previous = CURRENT.with_borrow(|c| c.clone());
    if previous.as_ref() == Some(&name) {
        if enabled() { remember(&name); }
        // окно могли пересоздать после трея
        return show();
    }
    CURRENT.with_borrow_mut(|c| *c = Some(name.clone()));
    if enabled() { apply(&name); }
    // при первом запуске выход ещё не открыт, переоткрывать нечего
    if previous.is_some() {
        if with(|s| is_playing(s)) {
            reopen();
        } else {
            // на паузе только отпускаем старое устройство: играть начнёт по кнопке
            with(|s| {
                if s.audio.is_none() { return; }
                s.resume = Some(position(s));
                s.next = None;
                s.fading = None;
                s.audio = None;
            });
        }
    } else if with(|s| s.audio.is_some()) {
        reload();
    }
    show();
    update();
}

/// Следит за устройством по умолчанию в отдельном потоке.
pub fn start() {
    std::thread::spawn(|| loop {
        if let Some(name) = effective() {
            if slint::invoke_from_event_loop(move || seen(name)).is_err() { return; }
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}
