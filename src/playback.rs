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

pub(crate) struct Queued { pub(crate) index: usize, total: Duration, lead: Duration, tail: Duration, fade_out: fx::FadeOut }

/// Открытый трек, готовый к постановке в плеер.
struct Opened { source: Box<dyn Source + Send>, total: Duration, lead: Duration, tail: Duration, fade_out: fx::FadeOut }

/// `resume` — позиция, с которой продолжать; без неё тишина в начале пропускается.
fn prepare(path: &Path, set: fx::Sound, resume: Option<Duration>) -> Result<Opened, String> {
    let file = File::open(path).map_err(|e| format!("Не открывается файл: {e}"))?;
    let mut source = Decoder::try_from(file).map_err(|e| format!("Не декодируется: {e}"))?;
    let total = source.total_duration().unwrap_or_default();
    let edges = if set.skip { edges::get(path) } else { None }.unwrap_or_default();
    if set.skip || set.smart { edges::request(path); }
    if set.rg { loudness::request(path); }
    let tail = Duration::from_millis(edges.silence).min(total);
    let from = resume.unwrap_or(Duration::from_millis(edges.lead));
    let lead = if !from.is_zero() && source.try_seek(from).is_ok() { from } else { Duration::ZERO };
    let end = (!tail.is_zero()).then(|| total - tail);
    let fade_out = fx::FadeOut::default();
    let source = Box::new(fx::wrap(source, path, set, lead, end, fade_out.clone()));
    Ok(Opened { source, total, lead, tail, fade_out })
}

pub(crate) fn load(s: &mut State) -> Result<(), String> {
    let Some(path) = s.files.get(s.index) else { return Ok(()) };
    if s.audio.is_none() {
        let builder = match devices::chosen() {
            Some(device) => DeviceSinkBuilder::from_device(device),
            None => DeviceSinkBuilder::from_default_device(),
        };
        let sink = builder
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
    let opened = prepare(path, s.sound, s.resume.take())?;
    (s.total, s.offset, s.tail, s.fade_out) = (opened.total, opened.lead, opened.tail, opened.fade_out);
    player.append(opened.source);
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
    // взвешенный случайный порядок: оценки, избранное, давность, новизна
    let (stats, rated, now) = (library::stats(), smart::ratings(), library::now());
    let mut r = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    let keys: Vec<f64> = s.files.iter().map(|p| {
        r ^= r << 13; r ^= r >> 7; r ^= r << 17;
        let mut w = match rated.get(p) { Some(5) => 2.0, Some(4) => 1.5, Some(2) => 0.5, Some(1) => 0.2, _ => 1.0 };
        if s.favs.contains(p) { w *= 2.0; }
        // только что звучавшее отдыхает, давно забытое поднимается
        if let Some(v) = stats.get(p) {
            w *= match now.saturating_sub(v.1) { 0..21_600 => 0.25, 21_600..172_800 => 0.6, 2_592_001.. => 1.3, _ => 1.0 };
        }
        let age = p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(u64::MAX, |d| d.as_secs() / 86_400);
        w *= match age { 0..14 => 1.5, 14..60 => 1.2, _ => 1.0 };
        ((r % 1_000_000 + 1) as f64 / 1_000_001.0).powf(1.0 / w)
    }).collect();
    s.order.sort_by(|&a, &b| keys[b].total_cmp(&keys[a]));
    let groups: Vec<usize> = s.files.iter().map(|p| crate::shuffle::group(s.favs.contains(p), stats.get(p).map_or(0, |v| v.0))).collect();
    crate::shuffle::compose(&mut s.order, &groups, crate::shuffle::mode(), r);
    if let Some(at) = s.order.iter().position(|&i| i == s.index) { s.order.swap(0, at); }
    let known = index::artists_genres();
    let artists: Vec<String> = s.files.iter().map(|p| {
        let tagged = known.get(p).map(|v| v.0.clone()).filter(|a| !a.is_empty());
        let name = tagged.unwrap_or_else(|| stem(p).split_once(" - ").map_or_else(String::new, |v| v.0.into()));
        matching::main_artist(&name)
    }).collect();
    matching::spread(&mut s.order, &artists);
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
    // у конца трека проверяем, не идёт ли следом тот же альбом: тогда без наложения
    let album = s.sound.fade > 0 && remaining(s) < Duration::from_secs(30)
        && auto_next(s).is_some_and(|i| crate::gain::same_album(&s.files[s.index], &s.files[i]));
    if s.sound.fade > 0 && !album { return crossfade(s); }
    let Some((_, player)) = &s.audio else { return };
    if s.next.is_some() {
        if player.len() < 2 {
            let q = s.next.take().unwrap();
            (s.index, s.total, s.offset, s.tail, s.fade_out) = (q.index, q.total, q.lead, q.tail, q.fade_out);
            let path = &s.files[s.index];
            s.info = tags::read(path);
            if let Some(w) = &s.window { w.set_cover(tags::cover(path)); }
            library::remember(path);
            save_session(s);
        }
    } else if player.len() == 1 && !s.total.is_zero() && remaining(s) < Duration::from_secs(5) {
        let Some(i) = auto_next(s) else { return };
        let Ok(o) = prepare(&s.files[i], s.sound, None) else { return };
        player.append(o.source);
        s.next = Some(Queued { index: i, total: o.total, lead: o.lead, tail: o.tail, fade_out: o.fade_out });
    }
}

/// Сколько осталось до конца слышимой части.
fn remaining(s: &State) -> Duration {
    s.total.saturating_sub(s.tail).saturating_sub(position(s))
}

/// Следующий трек запускается вторым плеером, пока текущий затухает.
pub(crate) fn crossfade(s: &mut State) {
    let Some(i) = auto_next(s) else { return };
    let mut ms = s.sound.fade as u64 * 1000;
    if s.sound.smart {
        let measured = |i: usize| s.files.get(i).and_then(|p| edges::get(p));
        ms = edges::smart_fade(ms, measured(s.index), measured(i));
    }
    // совсем короткое затухание (трек обрывается сам) оставляем обрывом без наложения
    let ms = ms.max(100);
    let fade = Duration::from_millis(ms).mul_f64(s.sound.rate());
    let left = remaining(s);
    if s.total <= fade * 2 || left > fade { return; }
    let Ok(o) = prepare(&s.files[i], s.sound, None) else { return };
    let Some((sink, player)) = &mut s.audio else { return };
    let new = Player::connect_new(sink.mixer());
    new.set_volume(gain(s.volume));
    new.append(o.source.fade_in(Duration::from_millis(ms)));
    // уходящий трек затухает ровно за то, что ему осталось
    s.fade_out.store((left.div_f64(s.sound.rate()).as_millis() as u32).max(1), Ordering::Relaxed);
    s.fading = Some(std::mem::replace(player, new));
    (s.index, s.total, s.offset, s.tail, s.fade_out) = (i, o.total, o.lead, o.tail, o.fade_out);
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
            "skip" => s.sound.skip = v == 1,
            "smart" => s.sound.smart = v == 1,
            "rg" => s.sound.rg = v == 1,
            "album" | "preamp" | "clip" | "same" => {
                crate::gain::command(key.as_str(), v);
                if let Some(w) = &s.window { w.set_gain_set(crate::views::model(crate::gain::values().to_vec())); }
            }
            k => {
                let shown = fx::gains(s.sound.eq);
                crate::eq::command(&mut s.sound.eq, k, v, shown);
                if let Some(w) = &s.window { w.set_eq_values(crate::views::model(crate::eq::values().to_vec())); }
            }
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
    auto::lyrics_tick();
    // края следующего трека измеряем заранее
    with(|s| {
        if !(s.sound.skip || s.sound.smart || s.sound.rg) || !is_playing(s) { return; }
        let Some(p) = auto_next(s).and_then(|i| s.files.get(i)) else { return };
        if s.sound.skip || s.sound.smart { edges::request(p); }
        if s.sound.rg { loudness::request(p); }
    });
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
