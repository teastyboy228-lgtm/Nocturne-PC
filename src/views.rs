//! Экраны окна и действия пользователя.
use crate::*;

pub(crate) fn source_title(key: &str) -> String {
    if let Some(name) = index::title(key) { return name; }
    if let Some(name) = key.strip_prefix("smart:") { return name.into(); }
    if key == "smart-edit" { return "Умный плейлист".into(); }
    match key {
        "" => String::new(),
        "home" => "Главная".into(),
        "playlists" => "Плейлисты".into(),
        "artists" => "Исполнители".into(),
        "albums" => "Альбомы".into(),
        "genres" => "Жанры".into(),
        queue::FILE => "Своя очередь".into(),
        "look" => "Оформление".into(),
        "sound" => "Звук".into(),
        "tags" => "Редактор".into(),
        "bulk" => "Теги списка".into(),
        "lyr" => "Текст песни".into(),
        "stat" => "Статистика".into(),
        "top" => "Часто слушаю".into(),
        "old" => "Давно не слушал".into(),
        "new" => "Новое".into(),
        "all" => "Все треки".into(),
        k if k.starts_with("filter:") => "Фильтр".into(),
        "dups" => "Дубликаты".into(),
        "fav" => "Избранное".into(),
        "history" => "История".into(),
        k => Path::new(k.trim_start_matches("dir:")).file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    }
}

pub(crate) fn stem(p: &Path) -> slint::SharedString {
    p.file_stem().unwrap_or_default().to_string_lossy().as_ref().into()
}

pub(crate) fn model<T: Clone + 'static>(v: Vec<T>) -> slint::ModelRc<T> {
    Rc::new(VecModel::from(v)).into()
}

pub(crate) fn show_sidebar(w: &Main) {
    w.set_folders(model(library::list("folders.txt").iter()
        .map(|d| Item { name: stem(d), key: format!("dir:{}", d.display()).into() }).collect()));
    w.set_playlists(model(library::playlists().into_iter()
        .filter_map(|n| Some(Item { key: library::playlist_file(&n)?.into(), name: n.into() })).collect()));
    w.set_smarts(model(smart::names().into_iter()
        .map(|n| Item { key: format!("smart:{n}").into(), name: n.into() }).collect()));
}

pub(crate) fn fill_view(s: &State) {
    let Some(w) = &s.window else { return };
    let stats = if s.view == "top" { library::stats() } else { Default::default() };
    let rated = smart::ratings();
    w.set_rows(model(s.view_items.iter().enumerate()
        .map(|(id, p)| {
            let name = match (s.view == "top").then(|| stats.get(p)).flatten() {
                Some(v) => format!("{}  ·  {}×", stem(p), v.0).into(),
                None => stem(p),
            };
            let name = match rated.get(p) {
                Some(&n) => format!("{name}  {}", smart::stars(n)).into(),
                None => name,
            };
            Row { name, id: id as i32 }
        })
        .filter(|r| r.name.to_lowercase().contains(&s.query))
        .collect()));
    select::show(s);
    fill_groups(s, w);
}

thread_local! {
    // обложка группы берётся у первого трека; читается только для видимых карточек
    static GROUP_FIRST: std::cell::RefCell<std::collections::HashMap<String, PathBuf>> = Default::default();
}

fn fill_groups(s: &State, w: &Main) {
    if !index::is_list(&s.view) {
        w.set_groups(model(Vec::new()));
        return;
    }
    let mut groups = index::groups(&s.view);
    crate::shell::arrange(&s.view, &mut groups);
    GROUP_FIRST.with_borrow_mut(|m| {
        m.clear();
        m.extend(groups.iter().filter_map(|g| Some((g.key.clone(), g.tracks.first()?.clone()))));
    });
    w.set_group_note(if !groups.is_empty() { String::new() } else if index::scanning() { reading_note() } else { "Пусто. Добавьте папку с музыкой в библиотеку.".into() }.into());
    w.set_groups(model(groups.into_iter()
        .filter(|g| g.name.to_lowercase().contains(&s.query) || g.sub.to_lowercase().contains(&s.query))
        .map(|g| Group { key: g.key.into(), name: g.name.into(), sub: g.sub.into() })
        .collect()));
}

pub(crate) fn group_cover(key: &str) -> slint::Image {
    GROUP_FIRST.with_borrow(|m| m.get(key).cloned()).map_or_else(Default::default, |p| cached_cover(&p))
}

fn reading_note() -> String {
    match index::progress() {
        (_, 0) => "Читаю теги…".into(),
        (done, total) => format!("Читаю теги: {done} из {total}"),
    }
}

/// Счётчик первого чтения: список не перестраиваем, меняем только надпись.
fn reading() {
    with(|s| {
        let Some(w) = &s.window else { return };
        if index::scanning() && index::is_list(&s.view) && !w.get_group_note().is_empty() { w.set_group_note(reading_note().into()); }
    });
}

/// Теги дочитаны в фоне: обновляем открытый раздел.
fn indexed() {
    let view = with(|s| s.window.is_some().then(|| s.view.clone()));
    if let Some(view) = view {
        if index::section(&view) != view || index::is_list(&view) || view == "all" || view.starts_with("smart:") { open_view(view); }
    }
}

/// Только показывает список: очередь и воспроизведение не меняются.
pub(crate) fn open_view(key: String) {
    if crate::filters::needs_tags(&key) { index::refresh(indexed, reading); }
    if crate::filters::needs_durations(&key) { crate::scan::start(false); }
    // поиск относится к одному экрану
    if key == "all" || index::is_list(index::section(&key)) { index::refresh(indexed, reading); }
    if select::sort_of(&key).0 == 2 { index::refresh(indexed, reading); }
    if key.strip_prefix("smart:").is_some_and(smart::needs_tags) { index::refresh(indexed, reading); }
    with(|s| {
        if s.view != key { select::reset(); s.query.clear(); if let Some(w) = &s.window { w.set_query("".into()); } }
        s.view = key;
        let home = s.view == "home";
        if s.view == "tags" {
            s.edit_path = s.edit_target.take().or_else(|| s.files.get(s.index).cloned());
            s.found_cover = None;
            if let Some(w) = &s.window { w.set_has_found_cover(false); }
            if let (Some(w), Some(p)) = (&s.window, &s.edit_path) {
                let [title, artist, album] = tags::fields(p);
                w.set_edit_title(title.into());
                w.set_edit_artist(artist.into());
                w.set_edit_album(album.into());
                w.set_edit_status(p.display().to_string().into());
            }
        }
        s.view_items = if home || index::is_list(&s.view) || matches!(s.view.as_str(), "playlists" | "look" | "sound" | "tags" | "bulk" | "lyr" | "stat" | "smart-edit") { Vec::new() } else { library::tracks(&s.view) };
        crate::shell::keep_tracks(&s.view, &mut s.view_items);
        select::sort(&mut s.view_items, &s.view);
        fill_view(s);
        s.lyrics_of = None; // перечитать при открытии
        if s.window.is_none() { return; }
        if home || s.view == "playlists" { show_home(s); }
        if s.view == "stat" { show_stats(s); }
        let Some(w) = &s.window else { return };
        crate::rows::header(w, &s.view, &s.view_items);
        w.set_view_title(source_title(&s.view).into());
        w.set_view_key(s.view.as_str().into());
        let library_list = s.view == "all" || s.view.starts_with("filter:");
        w.set_filter_labels(model(if library_list { crate::filters::labels(&s.view).map(slint::SharedString::from).to_vec() } else { Vec::new() }));
        w.set_in_playlist(s.view.starts_with("playlists/"));
        w.set_in_lib(matches!(index::section(&s.view), "all" | "fav" | "history" | "top" | "old" | "new" | "artists" | "albums" | "genres" | "playlists") || s.view.starts_with("dir:"));
        w.set_genre(crate::shell::genre().into());
        w.set_genre_names(model(crate::shell::genres()));
        w.set_section(index::section(&s.view).into());
        w.set_is_groups(index::is_list(&s.view));
        w.set_removable(s.view.starts_with("dir:") || s.view.starts_with("playlists/") || s.view.starts_with("smart:"));
        w.set_is_smart(s.view.starts_with("smart:"));
    });
}

// Щелчок по треку: показанный список становится очередью.
thread_local! {
    // обложки главной декодируются один раз, пока открыто окно
    static COVERS: std::cell::RefCell<std::collections::HashMap<PathBuf, slint::Image>> = Default::default();
}

pub(crate) fn cached_cover(path: &Path) -> slint::Image {
    COVERS.with_borrow_mut(|c| {
        if c.len() > 200 { c.clear(); }
        c.entry(path.into()).or_insert_with(|| tags::cover(path)).clone()
    })
}

pub(crate) fn forget_covers(path: Option<&Path>) {
    crate::rows::forget();
    COVERS.with_borrow_mut(|c| match path {
        Some(p) => { c.remove(p); }
        None => c.clear(),
    });
}

pub(crate) fn card(key: String, favs_mix: &[home::Mix]) -> Option<Card> {
    let (kind, rest) = key.split_once(':')?;
    let badge = match kind {
        "d" => if rest == "week" { "Неделя".into() } else { "День".into() },
        "m" => match rest.parse::<usize>() { Ok(0) => "Супермикс".into(), Ok(i) => format!("Мой микс {i:02}"), Err(_) => String::new() },
        _ => String::new(),
    };
    let (name, sub, first) = match kind {
        "m" => { let m = favs_mix.get(rest.parse::<usize>().ok()?)?; (m.name.clone(), m.artists.clone(), m.cover.clone()) }
        _ => {
            let first = home::tracks(&key).first()?.clone();
            match kind {
                "d" if rest == "week" => ("Микс недели".into(), "Давно не звучало".into(), first),
                "d" => ("Микс дня".into(), "Любимое и похожее".into(), first),
                "p" => (source_title(rest), "Плейлист".into(), first),
                "a" => (rest.split_once('|')?.1.into(), "Альбом".into(), first),
                _ => (stem(&first).into(), "Трек".into(), first),
            }
        }
    };
    let sub = if home::pins().contains(&key) { format!("Закреплено · {sub}") } else { sub };
    Some(Card { name: name.into(), sub: sub.into(), cover: if kind == "p" { crate::plcover::cover(rest, &first) } else { cached_cover(&first) }, key: key.into(), badge: badge.into() })
}

pub(crate) fn show_home(s: &mut State) {
    if s.mixes.is_empty() { s.mixes = home::mixes(&s.favs); }
    if s.stale.is_empty() {
        s.stale = library::tracks("old");
        s.stale.truncate(10);
    }
    let Some(w) = &s.window else { return };
    let cards = |keys: Vec<String>| model(keys.into_iter().filter_map(|k| card(k, &s.mixes)).collect());
    let daily = ["d:day".to_string(), "d:week".to_string()];
    w.set_mixes(cards(daily.into_iter().chain((0..s.mixes.len()).map(|i| format!("m:{i}"))).collect()));
    w.set_again(cards(home::again()));
    w.set_pinned(cards(home::pins()));
    // чем чаще запускают из блока, тем он выше; при равенстве — обычный порядок
    let usage = home::usage();
    let mut order = [1usize, 0, 2, 3];
    order.sort_by_key(|&i| std::cmp::Reverse(usage[i]));
    w.set_shelves(model(order.iter().map(|&i| crate::ShelfRow { id: i as i32, on: true }).collect()));
    crate::homemix::show(w);
    w.set_stale(cards(s.stale.iter().map(|p| format!("t:{}", p.display())).collect()));
    w.set_lists(cards(library::playlists().iter().filter_map(|n| Some(format!("p:{}", library::playlist_file(n)?))).collect()));
}

/// Запуск карточки с главной.
pub(crate) fn play_key(key: String) {
    with(|s| {
        let (items, index) = if let Some(i) = key.strip_prefix("m:").and_then(|i| i.parse::<usize>().ok()) {
            (s.mixes.get(i).map_or_else(Vec::new, |m| m.tracks.clone()), 0)
        } else if let Some(path) = key.strip_prefix("t:") {
            // трек играет внутри истории, чтобы после него было что слушать
            let path = PathBuf::from(path);
            let mut h = library::tracks("history");
            h.retain(|p| *p != path);
            h.insert(0, path);
            (h, 0)
        } else {
            (home::tracks(&key), 0)
        };
        if items.is_empty() { return; }
        if key.starts_with("p:") || key.starts_with("a:") { home::touch(key.clone()); }
        s.source = key.strip_prefix("p:").unwrap_or_default().into();
        s.files = items;
        s.index = index;
        s.resume = None;
        reorder(s);
        if let Some(w) = &s.window { fill_queue(s, w); }
    });
    start();
}

pub(crate) fn pin(key: String) {
    home::toggle_pin(&key);
    with(|s| if s.view == "home" { show_home(s) });
}

/// Играет готовый список с выбранного трека.
fn play_list(items: Vec<PathBuf>, index: usize) {
    if index >= items.len() { return; }
    with(|s| {
        s.source = Default::default();
        s.files = items;
        s.index = index;
        s.resume = None;
        reorder(s);
        if let Some(w) = &s.window { fill_queue(s, w); }
    });
    start();
}

pub(crate) fn play_from(index: i32) {
    with(|s| {
        let items = s.view_items.clone();
        if index < 0 || index as usize >= items.len() { return; }
        if s.view.starts_with("playlists/") { home::touch(format!("p:{}", s.view)); }
        s.source = s.view.clone();
        s.files = items;
        s.index = index as usize;
        s.resume = None;
        reorder(s);
        if let Some(w) = &s.window { fill_queue(s, w); }
    });
    start();
}

pub(crate) fn option(key: &str) {
    with(|s| {
        match key {
            "start" => s.opt.start ^= true,
            "top" => s.opt.top ^= true,
            "tray" => s.opt.tray ^= true,
            "click" => s.opt.click ^= true,
            "mini" => s.opt.mini ^= true,
            _ => system::set_autostart(!system::autostart()),
        }
        system::save_options(s.opt);
    });
    update();
}

pub(crate) fn save_tags() {
    with(|s| {
        let (Some(w), Some(p)) = (&s.window, &s.edit_path) else { return };
        let values = [w.get_edit_title(), w.get_edit_artist(), w.get_edit_album()].map(|v| v.to_string());
        match tags::write(p, values, s.found_cover.as_deref().filter(|_| w.get_use_cover())) {
            Ok(()) => { forget_covers(Some(p)); w.set_edit_status("Сохранено".into()) }
            Err(e) => w.set_edit_status(format!("Не сохранено: {e}").into()),
        }
        // размер файла изменился: играющий трек открываем заново с того же места
        if s.files.get(s.index) == Some(p) {
            s.info = tags::read(p);
            if let Some(paused) = s.audio.as_ref().filter(|(_, pl)| !pl.empty()).map(|(_, pl)| pl.is_paused()) {
                s.resume = Some(position(s));
                s.error = load(s).err();
                if let (true, Some((_, pl))) = (paused, &s.audio) { pl.pause(); }
            }
        }
    });
    update();
}

pub(crate) fn lib(action: slint::SharedString, arg: slint::SharedString) {
    let playlist = library::playlist_file(&arg);
    match action.as_str() {
        "star" => with(|s| {
            let Some(p) = s.files.get(s.index) else { return };
            match s.favs.iter().position(|f| f == p) {
                Some(i) => { s.favs.remove(i); }
                None => s.favs.push(p.clone()),
            }
            library::save("favorites.txt", &s.favs);
        }),
        "add-folder" => {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
            let mut folders = library::list("folders.txt");
            if !folders.contains(&dir) { folders.push(dir.clone()); }
            library::save("folders.txt", &folders);
            relink::start();
            open_view(format!("dir:{}", dir.display()));
        }
        "remove" => {
            if let Some(dir) = arg.strip_prefix("dir:") {
                let mut folders = library::list("folders.txt");
                folders.retain(|d| d != Path::new(dir));
                library::save("folders.txt", &folders);
            } else if let Some(path) = arg.strip_prefix("smart:").and_then(smart::file_of).and_then(|f| system::file(&f)) {
                let _ = std::fs::remove_file(path);
            } else if let Some(path) = system::file(&arg) {
                let _ = std::fs::remove_file(path);
            }
            open_view("home".into());
        }
        "save" => if let Some(f) = playlist { with(|s| library::save(&f, &s.files)); },
        "append" => if let Some(f) = playlist {
            with(|s| {
                let Some(p) = s.files.get(s.index) else { return };
                let mut items = library::list(&f);
                if !items.contains(p) { items.push(p.clone()); }
                library::save(&f, &items);
            });
        },
        "hide-track" | "hide-folder" | "unhide" => {
            match action.as_str() {
                "hide-track" => if let Some(p) = with(|s| s.files.get(s.index).cloned()) { crate::hidden::add(&[p]); },
                "hide-folder" => if let Some(dir) = rfd::FileDialog::new().pick_folder() { crate::hidden::add(&[dir]); },
                _ => library::save("hidden.txt", &[]),
            }
            let view = with(|s| { s.mixes.clear(); s.stale.clear(); if let Some(w) = &s.window { w.set_hidden_count(crate::hidden::count() as i32); } s.view.clone() });
            open_view(view);
        }
        "dups" => open_view("dups".into()),
        "summary" => crate::scan::start(true),
        // окна и запуск трека вызываются вне with
        "edit-file" => if let Some(p) = rfd::FileDialog::new().pick_file() {
            with(|s| s.edit_target = Some(p));
            open_view("tags".into());
        }
        "edit-list" => {
            open_view(crate::rows::last());
            crate::bulk::action("open".into(), 0);
        }
        "pl-shuffle" => {
            let (window, count) = with(|s| {
                s.shuffle = true;
                system::save_mode(s.shuffle, s.repeat);
                if let Some(w) = &s.window { w.set_shuffle(true); }
                (s.window.as_ref().map(slint::ComponentHandle::clone_strong), s.view_items.len())
            });
            if let Some(w) = window.filter(|_| count > 0) { w.invoke_play_item((library::now() as usize % count) as i32); }
        }
        "pl-next" | "pl-last" => {
            let items = with(|s| s.view_items.clone());
            crate::queue::add_many(&items, action.as_str() == "pl-next");
        }
        "pl-art" | "pl-art-reset" => {
            // окно выбора файла открывается вне with
            if action.as_str() == "pl-art" { crate::plcover::choose(&arg); } else { crate::plcover::reset(&arg); }
            with(|s| if let Some(w) = &s.window { show_sidebar(w); });
            open_view(with(|s| s.view.clone()));
        }
        "side" => {
            let mini = arg == "1";
            system::write("sidebar.txt", arg.to_string());
            with(|s| if let Some(w) = &s.window { w.set_side_mini(mini); });
        }
        "mix-play" => play_list(crate::homemix::mix(), arg.parse().unwrap_or(0)),
        "artist-play" => play_list(crate::homemix::artist(), arg.parse().unwrap_or(0)),
        "card-next" | "card-queue" => crate::queue::add_many(&home::tracks(&arg), action.as_str() == "card-next"),
        "card-shuffle" => {
            let items = home::tracks(&arg);
            if items.is_empty() { return; }
            let at = library::now() as usize % items.len();
            with(|s| { s.shuffle = true; system::save_mode(s.shuffle, s.repeat); if let Some(w) = &s.window { w.set_shuffle(true); } });
            play_list(items, at);
        }
        "home-used" => crate::home::used(arg.parse().unwrap_or(9)),
        "queue-move" => {
            if let Some((id, by)) = arg.split_once(':') { crate::queue::move_by(id.parse().unwrap_or(0), by.parse().unwrap_or(0)); }
        }
        "open-card" => if let Some(key) = arg.strip_prefix("p:") { open_view(key.into()) },
        "genre" => {
            crate::shell::set_genre(&arg);
            let view = with(|s| s.view.clone());
            open_view(view);
        }
        // окно открывается вне with: у него свой цикл событий
        "info" => if let Some(p) = with(|s| s.files.get(s.index).cloned()) { crate::info::show(&p); },
        "clear-queue" => crate::queue::clear(),
        "clear-history" => {
            library::save("history.txt", &[]);
            let view = with(|s| s.view.clone());
            open_view(view);
        }
        k if k.starts_with("look-") => {
            // окно выбора файла открывается вне with: оно крутит свой цикл событий
            let window = with(|s| s.window.as_ref().map(slint::ComponentHandle::clone_strong));
            if let Some(w) = window { crate::custom::command(&w, &k[5..], &arg); }
        }
        "covers" => crate::covers::all(),
        "shuffle-mode" => {
            crate::shuffle::set_mode(arg.parse().unwrap_or(0));
            // выбор режима сразу включает перемешивание и пересобирает порядок
            with(|s| {
                s.shuffle = true;
                crate::playback::reorder(s);
                system::save_mode(s.shuffle, s.repeat);
                if let Some(w) = &s.window { w.set_shuffle(true); w.set_shuffle_mode(crate::shuffle::mode() as i32); }
            });
        }
        "filter" => {
            let view = with(|s| s.view.clone());
            open_view(crate::filters::next(&view, &arg));
        }
        "min-len" => {
            let secs = arg.parse().unwrap_or(0);
            crate::scan::set_min(secs);
            let view = with(|s| { s.mixes.clear(); s.stale.clear(); if let Some(w) = &s.window { w.set_min_len(secs as i32); } s.view.clone() });
            open_view(view);
        }
        "pin-track" => {
            if let Some(p) = with(|s| s.files.get(s.index).cloned()) {
                let key = format!("t:{}", p.display());
                if !home::pins().contains(&key) { pin(key); }
            }
        }
        "rate" => {
            if let Some(p) = with(|s| s.files.get(s.index).cloned()) {
                smart::rate(&p, arg.parse().unwrap_or(0));
                let view = with(|s| s.view.clone());
                open_view(view);
            }
        }
        _ => {}
    }
    with(|s| if let Some(w) = &s.window { show_sidebar(w); });
    update();
}

pub(crate) fn save_look() {
    with(|s| {
        let Some(w) = &s.window else { return };
        let th = w.global::<Th>();
        system::save_look(th.get_mode(), th.get_pick(), s.compact);
    });
}

pub(crate) fn set_size(w: &Main, width: f32, height: f32) {
    let win = w.window();
    win.set_maximized(false);
    win.set_size(slint::LogicalSize::new(width, height));
}

pub(crate) fn toggle_compact() {
    with(|s| {
        s.compact = !s.compact;
        let Some(w) = &s.window else { return };
        w.set_compact(s.compact);
        w.set_device_menu(false);
        let (width, height) = if s.compact { (780.0, 128.0) } else { (1200.0, 720.0) };
        // размер меняем после пересчёта ограничений окна
        Timer::single_shot(Duration::from_millis(50), move || with(|s| if let Some(w) = &s.window { set_size(w, width, height) }));
    });
    save_look();
}

pub(crate) fn search(query: slint::SharedString) {
    with(|s| {
        s.query = query.to_lowercase();
        fill_view(s);
    });
}

/// Обновляет окно и включает таймер только на время воспроизведения.
pub(crate) fn update() {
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

pub(crate) fn w_refresh(s: &mut State, name: Option<String>, playing: bool) {
        let Some(w) = s.window.as_ref().map(|w| w.clone_strong()) else { return };
        w.set_artist(s.info.artist.as_str().into());
        let byline: Vec<&str> = [s.info.artist.as_str(), s.info.album.as_str()].into_iter().filter(|v| !v.is_empty()).collect();
        let sleep = s.sleep.label();
        let speed = if s.sound.rate() == 1.0 { String::new() } else { format!("{}×", s.sound.rate()) };
        let rating = s.files.get(s.index).map_or(0, |p| smart::ratings().get(p).copied().unwrap_or(0));
        w.set_rating(rating as i32);
        let mut line = vec![sleep.clone(), speed, ab::label(s), byline.join(" • "), smart::stars(rating)];
        line.retain(|v| !v.is_empty());
        w.set_byline(line.join(" · ").into());
        w.set_speed((s.sound.rate() * 100.0).round() as i32);
        let at = |d: Duration| if s.total.is_zero() { -1.0 } else { d.as_secs_f32() / s.total.as_secs_f32() };
        let marks = ab::marks(s);
        w.set_ab_a(marks.map_or(-1.0, |m| at(m.a)));
        w.set_ab_b(marks.and_then(|m| m.b).map_or(-1.0, at));
        w.set_sleep_label(sleep.into());
        // цвет нижней панели меняется вместе с треком
        let current = s.files.get(s.index).cloned();
        if s.tint_of != current {
            set_tint(&w, &w.get_cover());
            s.tint_of = current;
        }
        w.set_volume(s.volume);
        let pos = position(s);
        w.set_expanded(s.expanded);
        w.set_tab(s.tab);
        if s.expanded { show_expanded(s, &w); }
        if s.expanded && s.tab == 1 {
            let path = s.files.get(s.index).cloned();
            if s.lyrics_of != path {
                s.lyrics = path.as_deref().map_or_else(Vec::new, lyrics::load);
                s.lyrics_of = path;
                w.set_synced(s.lyrics.iter().any(|l| l.at.is_some()));
                w.set_lyric_status("".into());
                w.set_lyrics(model(s.lyrics.iter().map(|l| l.text.as_str().into()).collect::<Vec<slint::SharedString>>()));
            }
            let now = pos.as_secs_f32() + 0.3;
            let line = s.lyrics.iter().rposition(|l| l.at.is_some_and(|t| t <= now));
            w.set_lyric_line(line.map_or(-1, |i| i as i32));
        }
        w.set_current(s.index as i32);
        w.set_current_row(w.get_queue().iter().position(|r| r.id == s.index as i32).map_or(0, |i| i as i32));
        w.set_o_start(s.opt.start);
        w.set_o_top(s.opt.top);
        w.set_o_tray(s.opt.tray);
        w.set_o_click(s.opt.click);
        w.set_o_mini(s.opt.mini);
        w.set_o_auto(system::autostart());
        let a = auto::load();
        w.set_auto_genres(a.genres);
        w.set_auto_lyrics(a.lyrics);
        w.set_genre_level(a.level as i32);
        w.set_lyrics_dir(lyrics::folder().map_or_else(String::new, |d| d.display().to_string()).into());
        w.set_shuffle(s.shuffle);
        w.set_eq(s.sound.eq);
        w.set_eq_values(model(crate::fx::shown(s.sound.eq)));
        w.set_rg(s.sound.rg);
        w.set_fade(s.sound.fade);
        w.set_skip(s.sound.skip);
        w.set_smart_fade(s.sound.smart);
        w.set_starred(s.files.get(s.index).is_some_and(|p| s.favs.contains(p)));
        w.set_source(source_title(&s.source).into());
        w.set_repeat(s.repeat as i32);
        let mmss = |d: Duration| format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60);
        w.set_track(s.error.clone().or(name).unwrap_or_else(|| "Файл не выбран".into()).into());
        w.set_time(format!("{} / {}", mmss(pos), mmss(s.total)).into());
        w.set_progress(if s.total.is_zero() { 0.0 } else { (pos.as_secs_f32() / s.total.as_secs_f32()).min(1.0) });
        w.set_playing(playing);
}

pub(crate) fn fill_queue(s: &State, w: &Main) {
    let rows: Vec<Row> = s.files.iter().enumerate()
        .filter_map(|(id, p)| {
            let name = p.file_stem().unwrap_or_default().to_string_lossy();
            Some(Row { name: name.as_ref().into(), id: id as i32 })
        })
        .collect();
    w.set_queue(Rc::new(VecModel::from(rows)).into());
}

/// Щелчок по строке синхронизированного текста перематывает к ней.
pub(crate) fn lyric_click(i: i32) {
    let x = with(|s| {
        let at = s.lyrics.get(i as usize)?.at?;
        (!s.total.is_zero()).then(|| at / s.total.as_secs_f32())
    });
    if let Some(x) = x { seek(x); }
}

fn show_stats(s: &State) {
    let Some(w) = &s.window else { return };
    let stats = library::stats();
    let mut top: Vec<_> = stats.iter().collect();
    top.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    let mut artists = std::collections::HashMap::<String, u32>::new();
    for (p, v) in &top {
        if let Some((a, _)) = stem(p).split_once(" - ") { *artists.entry(a.into()).or_default() += v.0; }
    }
    let mut artists: Vec<_> = artists.into_iter().collect();
    artists.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let week = top.iter().filter(|(_, v)| library::now().saturating_sub(v.1) < 7 * 86_400).count();
    let mut lines = vec![
        format!("Прослушиваний: {}", top.iter().map(|(_, v)| v.0).sum::<u32>()),
        format!("Разных треков: {}, из них за последнюю неделю: {week}", top.len()),
        String::new(), "Топ треков".into(),
    ];
    lines.extend(top.iter().take(10).enumerate().map(|(i, (p, v))| format!("{}. {}  ·  {}×", i + 1, stem(p), v.0)));
    lines.extend([String::new(), "Топ исполнителей".into()]);
    lines.extend(artists.iter().take(10).enumerate().map(|(i, (a, n))| format!("{}. {a}  ·  {n}×", i + 1)));
    w.set_stats(model(lines.into_iter().map(slint::SharedString::from).collect()));
}

/// Поиск идёт в отдельном потоке, окно не подвисает.
pub(crate) fn find_lyrics() {
    let job = with(|s| {
        let w = s.window.as_ref()?;
        let path = s.files.get(s.index)?.clone();
        if path.with_extension("lrc").exists() || lyrics::target(&path).exists() {
            w.set_lyric_status("Уже есть .lrc без меток, он не перезаписывается".into());
            return None;
        }
        if s.info.artist.is_empty() {
            w.set_lyric_status("Заполните исполнителя в «Теги трека»".into());
            return None;
        }
        w.set_lyric_status("Ищу…".into());
        Some((path, s.info.artist.clone(), s.info.title.clone(), s.total.as_secs_f64()))
    });
    let Some((path, artist, title, seconds)) = job else { return };
    std::thread::spawn(move || {
        let result = online::synced_lyrics(&artist, &title, seconds);
        let _ = slint::invoke_from_event_loop(move || {
            let message = match result {
                Ok(text) => match std::fs::write(lyrics::target(&path), text) {
                    Ok(()) => { with(|s| s.lyrics_of = None); None }
                    Err(e) => Some(format!("Не удалось сохранить: {e}")),
                },
                Err(e) => Some(e),
            };
            update();
            if let Some(m) = message {
                with(|s| if let Some(w) = &s.window { if s.files.get(s.index) == Some(&path) { w.set_lyric_status(m.into()); } });
            }
        });
    });
}

pub(crate) fn pick_lyrics_dir(reset: bool) {
    if reset {
        lyrics::set_folder(None);
    } else {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
        lyrics::set_folder(Some(&dir));
    }
    with(|s| s.lyrics_of = None);
    update();
}

/// Подставляет найденное в поля; в файл пишется только по «Сохранить».
pub(crate) fn find_tags() {
    let job = with(|s| {
        let w = s.window.as_ref()?;
        let path = s.edit_path.clone()?;
        let (artist, title) = (w.get_edit_artist(), w.get_edit_title());
        let query = if title.is_empty() { stem(&path).to_string() } else { format!("{artist} {title}") };
        let length = File::open(&path).ok().and_then(|f| Decoder::try_from(f).ok()).and_then(|d| d.total_duration())?;
        w.set_edit_status("Ищу…".into());
        Some((path, query, length.as_secs_f64()))
    });
    let Some((path, query, seconds)) = job else { return };
    std::thread::spawn(move || {
        let result = online::find_tags(&query, seconds);
        let _ = slint::invoke_from_event_loop(move || with(|s| {
            if s.edit_path.as_ref() != Some(&path) { return; }
            let Some(w) = &s.window else { return };
            match result {
                Ok(f) => {
                    w.set_edit_title(f.title.into());
                    w.set_edit_artist(f.artist.into());
                    w.set_edit_album(f.album.into());
                    let image = f.cover.as_deref().map(tags::picture);
                    w.set_has_found_cover(image.is_some());
                    w.set_found_cover(image.unwrap_or_default());
                    w.set_use_cover(tags::cover(&path).size().width == 0);
                    s.found_cover = f.cover;
                    w.set_edit_status("Найдено. Проверьте и нажмите «Сохранить в файл»".into());
                }
                Err(e) => w.set_edit_status(e.into()),
            }
        }));
    });
}

/// -1 открывает и закрывает, 0 и 1 открывают нужную вкладку.
pub(crate) fn expand(tab: i32) {
    with(|s| {
        if tab < 0 {
            s.expanded = !s.expanded;
        } else {
            s.expanded = true;
            s.tab = tab;
        }
        // при следующем открытии всё строится заново, а память освобождается сразу
        s.upnext.clear();
        s.big_of = None;
        s.lyrics_of = None;
        if !s.expanded { if let Some(w) = &s.window { w.set_big_cover(Default::default()); w.set_upnext(model(Vec::new())); } }
    });
    update();
}

/// Цвет фона по обложке и подобранный к нему акцент.
fn set_tint(w: &Main, cover: &slint::Image) {
    let color = tint(cover);
    w.set_tint(color);
    let (r, g, b) = personal::vivid(color.red(), color.green(), color.blue());
    w.global::<Th>().set_cover(slint::Color::from_rgb_u8(r, g, b));
}

/// Цвет фона: средний по обложке, насыщенные пиксели весят больше.
fn tint(image: &slint::Image) -> slint::Color {
    let Some(pixels) = image.to_rgba8() else { return slint::Color::from_rgb_u8(42, 33, 64) };
    let [r, g, b] = crate::palette::dominant(pixels.as_slice().iter().step_by(5).map(|p| [p.r, p.g, p.b]));
    slint::Color::from_rgb_u8(r, g, b)
}

fn show_expanded(s: &mut State, w: &Main) {
    let path = s.files.get(s.index).cloned();
    if s.big_of != path {
        let small = path.as_deref().map_or_else(Default::default, cached_cover);
        set_tint(w, &small);
        let blur = personal::load().blur;
        w.set_backdrop(if blur { personal::backdrop(&small) } else { Default::default() });
        w.set_big_cover(path.as_deref().map_or_else(Default::default, |p| tags::cover_sized(p, 600)));
        s.big_of = path;
    }
    let at = s.order.iter().position(|&i| i == s.index).unwrap_or(0);
    let ids: Vec<usize> = s.order.iter().skip(at).take(30).copied().collect();
    if s.tab == 0 && s.upnext != ids {
        w.set_upnext(model(ids.iter().filter_map(|&id| {
            let p = s.files.get(id)?;
            let info = tags::read(p);
            let secs = tags::seconds(p);
            Some(Next {
                title: info.title.into(), artist: info.artist.into(),
                time: format!("{}:{:02}", secs / 60, secs % 60).into(),
                cover: cached_cover(p), id: id as i32,
            })
        }).collect()));
        s.upnext = ids;
    }
}
