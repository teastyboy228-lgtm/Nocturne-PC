//! Действия с треком из меню и правка очереди.
use crate::*;

/// Своя очередь сохраняется и переживает перезапуск.
pub const FILE: &str = "queue.txt";

/// Откуда вызвано меню: 0 список экрана, 1 панель очереди, 2 «Далее» (порядок проигрывания).
pub(crate) fn act(action: slint::SharedString, from: i32, id: i32, arg: slint::SharedString) {
    let id = id.max(0) as usize;
    // 3 — строка «Миксов треков» на главной
    let source = match from { 0 => 0, 3 => 2, _ => 1 };
    let Some(path) = crate::rows::path(source, id as i32) else { return };
    match action.as_str() {
        "next" => edit(|s| insert(s, &path, true)),
        "last" => edit(|s| insert(s, &path, false)),
        "up" => edit(|s| shift(s, id, -1, from == 2)),
        "down" => edit(|s| shift(s, id, 1, from == 2)),
        // играющий трек из очереди не убирается
        "remove" => edit(|s| if id != s.index { remove(s, id) }),
        "add" => if let Some(f) = library::playlist_file(&arg) {
            let mut items = library::list(&f);
            if !items.contains(&path) { items.push(path); }
            library::save(&f, &items);
        },
        "unlist" => {
            let view = with(|s| s.view.clone());
            let mut items = library::list(&view);
            items.retain(|p| *p != path);
            library::save(&view, &items);
            open_view(view);
        }
        "rate" => {
            smart::rate(&path, arg.parse().unwrap_or(0));
            let view = with(|s| s.view.clone());
            open_view(view);
            update();
        }
        "star" => {
            with(|s| {
                match s.favs.iter().position(|f| *f == path) {
                    Some(i) => { s.favs.remove(i); }
                    None => s.favs.push(path.clone()),
                }
                library::save("favorites.txt", &s.favs);
            });
            let view = with(|s| s.view.clone());
            if view == "fav" { open_view(view); }
            update();
        }
        "pin" => {
            let key = format!("t:{}", path.display());
            if !home::pins().contains(&key) { pin(key); }
        }
        "pin-album" => if let Some(key) = home::album_key(&path) {
            if !home::pins().contains(&key) { pin(key); }
        },
        "tags" => {
            with(|s| {
                s.edit_target = Some(path);
                if s.expanded { s.expanded = false; }
            });
            open_view("tags".into());
            update();
        }
        "reveal" => system::reveal(&path),
        "delete" => delete(&path),
        _ => {}
    }
}

/// Несколько треков разом: следующими или в конец, в порядке списка.
pub(crate) fn add_many(paths: &[PathBuf], next: bool) {
    edit(|s| {
        if s.files.is_empty() {
            s.files = paths.to_vec();
            s.index = 0;
            reorder(s);
        } else if next {
            for p in paths.iter().rev() { insert(s, p, true); }
        } else {
            for p in paths { insert(s, p, false); }
        }
    });
}

/// Правит очередь и следит за уже подготовленным следующим треком.
fn edit(change: impl FnOnce(&mut State)) {
    with(|s| {
        let prepared = s.next.as_ref().and_then(|q| s.files.get(q.index).cloned());
        let before = (s.files.clone(), s.order.clone());
        change(s);
        if before == (s.files.clone(), s.order.clone()) { return; }
        if let Some(path) = prepared {
            let now = auto_next(s);
            if now.and_then(|i| s.files.get(i)) == Some(&path) {
                if let (Some(i), Some(next)) = (now, &mut s.next) { next.index = i; }
            } else if let Some(paused) = s.audio.as_ref().map(|(_, p)| p.is_paused()) {
                // в плеере ждёт уже не тот трек: перезагружаем текущий с того же места
                s.resume = Some(position(s));
                s.error = load(s).err();
                if let (true, Some((_, p))) = (paused, &s.audio) { p.pause(); }
            }
        }
        library::save(FILE, &s.files);
        s.source = FILE.into();
        s.upnext.clear();
        if let Some(w) = &s.window { fill_queue(s, w); }
        save_session(s);
    });
    update();
}

fn remove(s: &mut State, i: usize) {
    s.files.remove(i);
    s.order.retain(|&o| o != i);
    for o in &mut s.order { if *o > i { *o -= 1; } }
    if s.index > i { s.index -= 1; }
}

fn insert(s: &mut State, path: &Path, next: bool) {
    if let Some(i) = s.files.iter().position(|p| p == path) {
        if i == s.index { return; }
        remove(s, i);
    }
    if s.files.is_empty() {
        s.files.push(path.into());
        s.order = vec![0];
        s.index = 0;
        return;
    }
    let at = if next { s.index + 1 } else { s.files.len() };
    let place = if next { s.order.iter().position(|&o| o == s.index).map_or(s.order.len(), |p| p + 1) } else { s.order.len() };
    s.files.insert(at, path.into());
    for o in &mut s.order { if *o >= at { *o += 1; } }
    s.order.insert(place, at);
}

fn shift(s: &mut State, id: usize, delta: isize, by_order: bool) {
    if by_order {
        // в «Далее» строки двигаются только после играющего трека
        let (Some(cur), Some(a)) = (s.order.iter().position(|&o| o == s.index), s.order.iter().position(|&o| o == id)) else { return };
        let Some(b) = a.checked_add_signed(delta) else { return };
        if a <= cur || b <= cur || b >= s.order.len() { return; }
        if s.shuffle { s.order.swap(a, b); } else { swap(s, s.order[a], s.order[b]); }
    } else if let Some(b) = id.checked_add_signed(delta).filter(|&b| b < s.files.len()) {
        swap(s, id, b);
    }
}

/// Меняет два трека местами в списке; при перемешивании порядок проигрывания прежний.
fn swap(s: &mut State, a: usize, b: usize) {
    s.files.swap(a, b);
    let other = |i: usize| if i == a { b } else if i == b { a } else { i };
    s.index = other(s.index);
    if s.shuffle { for o in &mut s.order { *o = other(*o); } }
}

fn delete(path: &Path) {
    // диалог открываем без захвата состояния: у него свой цикл сообщений
    let answer = rfd::MessageDialog::new()
        .set_title("Nocturne")
        .set_description(format!("Переместить в корзину?\n{}", path.display()))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if answer != rfd::MessageDialogResult::Yes { return; }
    let current = with(|s| s.files.get(s.index).is_some_and(|p| p == path));
    let playing = with(|s| is_playing(s));
    let mut restarted = false;
    if current {
        // уходим с удаляемого трека и отпускаем файл
        let moved = with(|s| {
            let next = neighbor(s, 1).filter(|&i| i != s.index);
            if let Some(i) = next { s.index = i; s.resume = None; }
            // убираем вывод целиком: пустой плеер таймер принял бы за конец трека
            s.audio = None;
            s.fading = None;
            s.next = None;
            next.is_some()
        });
        if moved && playing { start(); restarted = true; }
    }
    if let Err(e) = trash::delete(path) {
        log(&format!("не удалён {path:?}: {e}"));
        rfd::MessageDialog::new().set_title("Nocturne").set_description(format!("Не удалось удалить: {e}")).show();
        return;
    }
    edit(|s| if let Some(i) = s.files.iter().position(|p| p == path) {
        remove(s, i);
        if s.index >= s.files.len() { s.index = 0; }
    });
    // если следующего трека не было, показываем оставшийся без запуска
    if current && !restarted {
        with(|s| {
            s.resume = Some(Duration::ZERO);
            s.total = Duration::ZERO;
            s.info = s.files.get(s.index).map_or_else(Default::default, |p| tags::read(p));
            if let Some(w) = &s.window { w.set_cover(s.files.get(s.index).map_or_else(Default::default, |p| tags::cover(p))); }
        });
    }
    let view = with(|s| { s.mixes.clear(); s.stale.clear(); s.view.clone() });
    open_view(view);
    update();
}

/// Оставляет в очереди только играющий трек.
pub(crate) fn clear() {
    edit(|s| {
        let Some(current) = s.files.get(s.index).cloned() else { return };
        s.files = vec![current];
        s.order = vec![0];
        s.index = 0;
    });
}

/// Перетаскивание в очереди: трек `id` сдвигается на `by` строк.
pub(crate) fn move_by(id: usize, by: i32) {
    edit(|s| {
        let Some(from) = s.order.iter().position(|&i| i == id) else { return };
        let to = (from as i32 + by).clamp(0, s.order.len() as i32 - 1) as usize;
        let item = s.order.remove(from);
        s.order.insert(to, item);
    });
}
