//! Воспроизведение: очередь, переходы, перемотка.
use crate::*;

/// Файл из командной строки или диалога: очередь = все mp3 из той же папки.
pub(crate) fn open(path: PathBuf) {
    open_queue(path);
    start();
}

pub(crate) fn open_queue(path: PathBuf) {
    with(|s| s.source.clear());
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

pub(crate) fn load(s: &mut State) -> Result<(), String> {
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
    s.fading = None;
    s.offset = Duration::ZERO;
    s.watch = Default::default();
    let file = File::open(path).map_err(|e| format!("Не открывается файл: {e}"))?;
    let mut source = Decoder::try_from(file).map_err(|e| format!("Не декодируется: {e}"))?;
    s.total = source.total_duration().unwrap_or_default();
    if let Some(at) = s.resume.take() {
        if source.try_seek(at).is_ok() { s.offset = at; }
    }
    player.append(fx::wrap(source, path, s.sound, s.offset, s.total));
    player.play();
    s.info = tags::read(path);
    if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
    Ok(())
}

pub(crate) fn start() {
    with(|s| s.counted = None);
    with(|s| {
        s.error = load(s).err();
        // битый или удалённый файл не должен останавливать очередь
        for _ in 1..s.files.len() {
            let Some(e) = s.error.as_ref().filter(|e| e.starts_with("Не открывается") || e.starts_with("Не декодируется")) else { break };
            log(&format!("пропущен {:?}: {e}", s.files.get(s.index)));
            let Some(i) = neighbor(s, 1) else { break };
            s.index = i;
            s.error = load(s).err();
        }
        save_session(s);
        if let (None, Some(p)) = (&s.error, s.files.get(s.index)) { library::remember(p); }
    });
    update();
}

pub(crate) const EXT: [&str; 5] = ["mp3", "flac", "m4a", "ogg", "wav"];

pub(crate) static DEVICE_LOST: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_audio(p: &Path) -> bool {
    p.extension().is_some_and(|x| EXT.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Порядок проигрывания; при перемешивании текущий трек встаёт первым.
pub(crate) fn reorder(s: &mut State) {
    s.order = (0..s.files.len()).collect();
    if !s.shuffle || s.order.len() < 2 { return; }
    // взвешенный случайный порядок: избранное раньше, недавно слушанное позже
    let (stats, now) = (library::stats(), library::now());
    let mut r = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    let keys: Vec<f64> = s.files.iter().map(|p| {
        r ^= r << 13; r ^= r >> 7; r ^= r << 17;
        let mut w = if s.favs.contains(p) { 3.0 } else { 1.0 };
        if stats.get(p).is_some_and(|v| now.saturating_sub(v.1) < 86_400) { w *= 0.2; }
        ((r % 1_000_000 + 1) as f64 / 1_000_001.0).powf(1.0 / w)
    }).collect();
    s.order.sort_by(|&a, &b| keys[b].total_cmp(&keys[a]));
    if let Some(at) = s.order.iter().position(|&i| i == s.index) { s.order.swap(0, at); }
}

pub(crate) fn neighbor(s: &State, delta: isize) -> Option<usize> {
    let at = s.order.iter().position(|&i| i == s.index)? as isize + delta;
    let len = s.order.len() as isize;
    if s.repeat == 1 { return s.order.get(at.rem_euclid(len) as usize).copied(); }
    s.order.get(usize::try_from(at).ok()?).copied()
}

pub(crate) fn auto_next(s: &State) -> Option<usize> {
    if s.repeat == 2 { Some(s.index) } else { neighbor(s, 1) }
}

pub(crate) fn step(delta: isize) {
    let moved = with(|s| {
        let i = neighbor(s, delta);
        if let Some(i) = i { s.index = i; s.resume = None; }
        i.is_some()
    });
    if moved { start(); }
}

/// За 5 секунд до конца ставит следующий трек в плеер, затем отмечает переход.
pub(crate) fn gapless(s: &mut State) {
    if s.fading.as_ref().is_some_and(|p| p.empty()) { s.fading = None; }
    // таймер «до конца трека»: следующий заранее не готовим
    if s.sleep.track_end { return; }
    // при повторе A–B следующий трек не нужен
    if ab::looping(s) { return; }
    if s.sound.fade > 0 { return crossfade(s); }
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
            library::remember(&s.files[i]);
        }
    } else if player.len() == 1 && !s.total.is_zero() && s.total.saturating_sub(position(s)) < Duration::from_secs(5) {
        let Some(i) = auto_next(s) else { return };
        let Some(source) = File::open(&s.files[i]).ok().and_then(|f| Decoder::try_from(f).ok()) else { return };
        s.next = Some((i, source.total_duration().unwrap_or_default()));
        let total = source.total_duration().unwrap_or_default();
        player.append(fx::wrap(source, &s.files[i], s.sound, Duration::ZERO, total));
    }
}

/// Следующий трек запускается вторым плеером, пока текущий затухает.
pub(crate) fn crossfade(s: &mut State) {
    let fade = Duration::from_secs(s.sound.fade as u64).mul_f64(s.sound.rate());
    if s.total <= fade * 2 || s.total.saturating_sub(position(s)) > fade { return; }
    let Some(i) = auto_next(s) else { return };
    let Some(source) = File::open(&s.files[i]).ok().and_then(|f| Decoder::try_from(f).ok()) else { return };
    let total = source.total_duration().unwrap_or_default();
    let Some((sink, player)) = &mut s.audio else { return };
    let new = Player::connect_new(sink.mixer());
    new.set_volume(gain(s.volume));
    new.append(fx::wrap(source, &s.files[i], s.sound, Duration::ZERO, total).fade_in(Duration::from_secs(s.sound.fade as u64)));
    s.fading = Some(std::mem::replace(player, new));
    s.index = i;
    s.total = total;
    s.offset = Duration::ZERO;
    s.info = tags::read(&s.files[i]);
    if let Some(w) = &s.window { w.set_cover(tags::cover(&s.files[i])); }
    library::remember(&s.files[i]);
    save_session(s);
}

/// Устройство пропало: бросаем старый вывод и через секунду открываем новый.
pub(crate) fn reopen() {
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
pub(crate) fn stalled(s: &mut State) -> bool {
    if !is_playing(s) { return false; }
    let pos = position(s);
    s.watch = if pos == s.watch.0 { (pos, s.watch.1.saturating_add(1)) } else { (pos, 0) };
    s.watch.1 >= 4
}

pub(crate) fn sound(key: slint::SharedString, v: i32) {
    with(|s| {
        match key.as_str() {
            "eq" => s.sound.eq = v,
            "fade" => s.sound.fade = v,
            _ => s.sound.rg = v == 1,
        }
        fx::save(s.sound);
        // применяем сразу: перезагружаем трек с той же позиции
        let Some(paused) = s.audio.as_ref().filter(|(_, p)| !p.empty()).map(|(_, p)| p.is_paused()) else { return };
        s.resume = Some(position(s));
        s.error = load(s).err();
        if let (true, Some((_, p))) = (paused, &s.audio) { p.pause(); }
    });
    update();
}

pub(crate) fn toggle_shuffle() {
    with(|s| { s.shuffle = !s.shuffle; reorder(s); system::save_mode(s.shuffle, s.repeat); });
    update();
}

pub(crate) fn cycle_repeat() {
    with(|s| { s.repeat = (s.repeat + 1) % 3; system::save_mode(s.shuffle, s.repeat); });
    update();
}

pub(crate) fn toggle() {
    with(|s| s.fading = None);
    let restart = with(|s| match &s.audio {
        Some((_, p)) if !p.empty() => {
            if p.is_paused() { p.play() } else { p.pause() }
            false
        }
        _ => true,
    });
    if restart { start() } else { update() }
}

pub(crate) fn is_playing(s: &State) -> bool {
    s.audio.as_ref().is_some_and(|(_, p)| !p.is_paused() && !p.empty())
}

/// Квадратичная шкала: на слух ровнее линейной.
pub(crate) fn gain(v: f32) -> f32 { v * v }

pub(crate) fn set_volume(v: f32) {
    with(|s| {
        s.volume = v.clamp(0.0, 1.0);
        if let Some((_, p)) = &s.audio { p.set_volume(gain(s.volume)); }
        system::save_volume(s.volume);
    });
    update();
}

pub(crate) fn seek(x: f32) {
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

pub(crate) fn position(s: &State) -> Duration {
    s.resume.unwrap_or_else(|| s.audio.as_ref().map_or(Duration::ZERO, |(_, p)| s.offset + p.get_pos().mul_f64(s.sound.rate())))
}

pub(crate) fn save_session(s: &State) {
    system::write("source.txt", s.source.clone());
    if let Some(path) = s.files.get(s.index) { system::save_session(path, position(s)); }
}

pub(crate) fn play(index: i32) {
    with(|s| { s.index = index.max(0) as usize; s.resume = None; });
    start();
}

pub(crate) fn nudge(secs: i32) {
    let x = with(|s| (!s.total.is_zero()).then(|| (position(s).as_secs_f32() + secs as f32) / s.total.as_secs_f32()));
    if let Some(x) = x { seek(x); }
}

/// Показывает прошлый трек, не открывая аудиоустройство и не играя.
pub(crate) fn restore() {
    let Some((path, at)) = system::load_session() else { return };
    let total = File::open(&path).ok().and_then(|f| Decoder::try_from(f).ok()).and_then(|d| d.total_duration());
    let Some(total) = total else { return };
    let key = system::read("source.txt").unwrap_or_default();
    open_queue(path.clone());
    let items = if key.is_empty() { Vec::new() } else { library::tracks(&key) };
    with(|s| {
        if let Some(i) = items.iter().position(|p| *p == path) {
            s.index = i;
            s.files = items;
            s.source = key;
            reorder(s);
            if let Some(w) = &s.window { fill_queue(s, w); }
        }
        s.total = total;
        s.resume = Some(at);
        if let Some(path) = s.files.get(s.index) {
            s.info = tags::read(path);
            if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
        }
    });
    update();
}

pub(crate) fn tick() {
    with(|s| if position(s).as_secs() % 10 == 0 { save_session(s) });
    if DEVICE_LOST.swap(false, Ordering::Relaxed) | with(stalled) { return reopen(); }
    with(gapless);
    // прослушиванием считаются 30 секунд или половина трека
    with(|s| {
        let need = (s.total / 2).min(Duration::from_secs(30));
        let Some(p) = s.files.get(s.index) else { return };
        if s.counted.as_ref() != Some(p) && is_playing(s) && position(s) >= need {
            library::count(p);
            home::touch(format!("t:{}", p.display()));
            // два трека альбома подряд: альбом попадает в «Послушать снова»
            let album = home::album_key(p);
            if album.is_some() && album == s.last_album { home::touch(album.clone().unwrap()); }
            s.last_album = album;
            s.counted = Some(p.clone());
        }
    });
    with(|s| if s.sleep.track_end && s.audio.as_ref().is_some_and(|(_, p)| p.empty()) { sleep::stop_at_end(s) });
    // пустой плеер: переход не был подготовлен или очередь кончилась
    let next = with(|s| s.audio.as_ref().filter(|(_, p)| p.empty() && !ab::looping(s)).and_then(|_| auto_next(s)));
    if let Some(i) = next { play(i as i32); }
    update();
}
