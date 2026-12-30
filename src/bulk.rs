//! Массовый редактор тегов: сначала предпросмотр, запись только после подтверждения.
use crate::*;
use lofty::{config::WriteOptions, file::{AudioFile, TaggedFile, TaggedFileExt}, probe::Probe, tag::{Accessor, ItemKey, Tag}};
use std::{cell::RefCell, sync::atomic::{AtomicBool, Ordering}};

static STOP: AtomicBool = AtomicBool::new(false);

/// Что сделать с выбранными файлами; пустое поле не меняется.
#[derive(Clone, Default)]
struct Form { artist: String, owner: String, album: String, genre: String, year: String, number: bool, names: bool, fix: bool }

type Change = Vec<(ItemKey, String)>;

const FIELDS: [(ItemKey, &str); 7] = [
    (ItemKey::TrackTitle, "Название"), (ItemKey::TrackArtist, "Исполнитель"), (ItemKey::AlbumArtist, "Исп. альбома"),
    (ItemKey::AlbumTitle, "Альбом"), (ItemKey::Genre, "Жанр"), (ItemKey::RecordingDate, "Год"), (ItemKey::TrackNumber, "№"),
];

#[derive(Default)]
struct Bulk { files: Vec<(PathBuf, bool)>, notes: Vec<String>, plan: Vec<(PathBuf, Change)>, run: u64, busy: bool }

thread_local! { static BULK: RefCell<Bulk> = RefCell::default(); }

// Windows-1252, байты 0x80..0x9F
const CP1252: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];

fn byte(c: char) -> Option<u8> {
    CP1252.iter().position(|&x| x == c).map(|i| 0x80 + i as u8).or_else(|| u8::try_from(c as u32).ok())
}

/// Чинит две частые поломки: UTF-8, прочитанный как Windows-1252, и Windows-1251, прочитанный как латиница.
pub fn fix_encoding(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(utf) = out.chars().map(byte).collect::<Option<Vec<u8>>>().and_then(|b| String::from_utf8(b).ok()) {
        out = utf;
    }
    let high = out.chars().filter(|c| ('À'..='ÿ').contains(c)).count();
    let latin = out.chars().filter(char::is_ascii_alphabetic).count();
    // «Beyoncé» и «Mötley» не трогаем: там обычных латинских букв больше
    if high > 1 && high > latin && out.chars().all(|c| byte(c).is_some()) {
        out = out.chars().map(|c| match c as u32 {
            n @ 0xC0..=0xFF => char::from_u32(0x410 + n - 0xC0).unwrap_or(c),
            0xA8 => 'Ё',
            0xB8 => 'ё',
            _ => c,
        }).collect();
    }
    out
}

/// «01. Исполнитель - Название» -> (исполнитель, название).
fn from_name(stem: &str) -> Option<(String, String)> {
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = stem.len() - rest.len();
    let stem = match rest.strip_prefix(['.', ')']).or_else(|| rest.strip_prefix(" -")) {
        Some(r) if (1..=3).contains(&digits) => r.trim_start(),
        _ => stem,
    };
    let (artist, title) = stem.split_once(" - ")?;
    let (artist, title) = (artist.trim(), title.trim());
    (!artist.is_empty() && !title.is_empty()).then(|| (artist.into(), title.into()))
}

fn open(path: &Path) -> Result<TaggedFile, Box<dyn std::error::Error>> {
    Ok(Probe::open(path)?.guess_file_type()?.read()?)
}

fn current(file: &TaggedFile, key: ItemKey) -> String {
    let tag = file.primary_tag().or_else(|| file.first_tag());
    tag.and_then(|t| t.get_string(key)).unwrap_or_default().to_string()
}

/// Новые значения только для тех полей, что действительно изменятся.
fn changes(path: &Path, file: &TaggedFile, form: &Form, number: usize) -> Change {
    let name = if form.names { from_name(&path.file_stem().unwrap_or_default().to_string_lossy()) } else { None };
    FIELDS.iter().filter_map(|&(key, _)| {
        let old = current(file, key);
        let typed = match key {
            ItemKey::TrackArtist => &form.artist,
            ItemKey::AlbumArtist => &form.owner,
            ItemKey::AlbumTitle => &form.album,
            ItemKey::Genre => &form.genre,
            ItemKey::RecordingDate => &form.year,
            _ => "",
        };
        let new = if !typed.is_empty() {
            typed.to_string()
        } else if key == ItemKey::TrackNumber && form.number {
            number.to_string()
        } else if let (ItemKey::TrackArtist, Some((a, _))) = (key, &name) {
            a.clone()
        } else if let (ItemKey::TrackTitle, Some((_, t))) = (key, &name) {
            t.clone()
        } else if form.fix {
            fix_encoding(&old)
        } else {
            return None;
        };
        // из «2019-03-01» год 2019 не делаем: дата уже точнее
        let same = new == old || (key == ItemKey::RecordingDate && old.starts_with(&format!("{new}-")));
        (!same).then_some((key, new))
    }).collect()
}

/// Заполняет только пустые альбом, жанр и год, которые не заданы вручную. Ok(false): подходящей записи нет.
fn online(path: &Path, file: &TaggedFile, change: &mut Change) -> Result<bool, String> {
    let empty: Vec<ItemKey> = [ItemKey::AlbumTitle, ItemKey::Genre, ItemKey::RecordingDate].into_iter()
        .filter(|&k| current(file, k).is_empty() && !change.iter().any(|c| c.0 == k)).collect();
    if empty.is_empty() { return Ok(true); }
    let name = from_name(&path.file_stem().unwrap_or_default().to_string_lossy());
    // исправленные и взятые из имени значения ищутся лучше старых
    let value = |key| change.iter().find(|c| c.0 == key).map(|c| c.1.clone()).unwrap_or_else(|| current(file, key));
    let (mut artist, mut title) = (value(ItemKey::TrackArtist), value(ItemKey::TrackTitle));
    if let Some((a, t)) = name {
        if artist.is_empty() { artist = a; }
        if title.is_empty() { title = t; }
    }
    if artist.is_empty() || title.is_empty() { return Ok(false); }
    // iTunes принимает около 20 запросов в минуту
    for _ in 0..31 {
        if STOP.load(Ordering::Relaxed) { return Ok(true); }
        std::thread::sleep(Duration::from_millis(100));
    }
    let seconds = file.properties().duration().as_secs_f64();
    let Some(found) = online::find_details(&artist, &title, seconds)? else { return Ok(false) };
    for key in empty {
        let new = match key { ItemKey::AlbumTitle => &found.album, ItemKey::Genre => &found.genre, _ => &found.year };
        if !new.is_empty() { change.push((key, new.clone())); }
    }
    Ok(true)
}

/// Пишет в копию, проверяет её и только потом заменяет оригинал.
fn write(path: &Path, change: &Change) -> Result<(), Box<dyn std::error::Error>> {
    let temp = PathBuf::from(format!("{}.nctmp", path.display()));
    let modified = path.metadata()?.modified()?;
    let result = (|| {
        std::fs::copy(path, &temp)?;
        let mut file = open(&temp)?;
        let kind = file.primary_tag_type();
        if file.primary_tag().is_none() {
            // переносим старые поля (например, из ID3v1), чтобы новый тег их не заслонил
            let mut tag = file.first_tag().cloned().unwrap_or_else(|| Tag::new(kind));
            tag.re_map(kind);
            file.insert_tag(tag);
        }
        let tag = file.primary_tag_mut().ok_or("формат без тегов")?;
        for (key, value) in change {
            let ok = match key {
                ItemKey::TrackNumber => { tag.set_track(value.parse()?); true }
                _ => tag.insert_text(*key, value.clone()),
            };
            if !ok { return Err("формат не поддерживает это поле".into()); }
        }
        file.save_to_path(&temp, WriteOptions::default())?;
        open(&temp)?;
        // дату файла сохраняем, иначе всё исправленное попадёт в «Новое»
        File::options().write(true).open(&temp)?.set_modified(modified)?;
        if std::fs::rename(&temp, path).is_err() {
            std::fs::copy(&temp, path)?; // оригинал занят плеером
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&temp);
    result
}

fn form(w: &Main) -> Form {
    let text = |v: slint::SharedString| v.trim().to_string();
    Form {
        artist: text(w.get_bulk_artist()), owner: text(w.get_bulk_owner()), album: text(w.get_bulk_album()),
        genre: text(w.get_bulk_genre()), year: text(w.get_bulk_year()),
        number: w.get_bulk_number(), names: w.get_bulk_names(), fix: w.get_bulk_fix(),
    }
}

fn show_rows(w: &Main, b: &Bulk) {
    w.set_bulk_rows(model(b.files.iter().zip(&b.notes).map(|((p, on), note)| Pick { name: stem(p), note: note.as_str().into(), on: *on }).collect()));
    w.set_bulk_selected(b.files.iter().filter(|f| f.1).count() as i32);
    w.set_bulk_planned(b.plan.len() as i32);
    w.set_bulk_busy(b.busy);
}

fn status(text: &str) {
    with(|s| if let Some(w) = &s.window { w.set_bulk_status(text.into()); });
}

fn refresh() {
    let window = with(|s| s.window.as_ref().map(|w| w.clone_strong()));
    if let Some(w) = window { BULK.with_borrow(|b| show_rows(&w, b)); }
}

/// Сбрасывает предпросмотр: выбор или поля изменились.
fn forget(b: &mut Bulk) {
    b.plan.clear();
    b.run += 1;
    b.notes.iter_mut().for_each(String::clear);
}

pub fn action(what: slint::SharedString, index: i32) {
    if what == "open" {
        if BULK.with_borrow(|b| b.busy) { open_view("bulk".into()); refresh(); return; }
        // берём то, что сейчас видно в списке, с учётом поиска
        // отмеченные треки, а без отметок всё, что сейчас видно в списке
        let mut files = select::picked();
        if files.is_empty() {
            files = with(|s| s.view_items.iter().filter(|p| stem(p).to_lowercase().contains(&s.query)).cloned().collect());
        }
        if files.is_empty() { return; }
        BULK.with_borrow_mut(|b| {
            b.notes = vec![String::new(); files.len()];
            b.files = files.into_iter().map(|p| (p, true)).collect();
            forget(b);
        });
        open_view("bulk".into());
        with(|s| if let Some(w) = &s.window {
            for set in [Main::set_bulk_artist, Main::set_bulk_owner, Main::set_bulk_album, Main::set_bulk_genre, Main::set_bulk_year] { set(w, "".into()); }
            w.set_bulk_number(false);
            w.set_bulk_names(false);
            w.set_bulk_fix(false);
            w.set_bulk_online(false);
            w.set_bulk_status("Пустые поля не меняются".into());
        });
        return refresh();
    }
    if what == "stop" { return STOP.store(true, Ordering::Relaxed); }
    if BULK.with_borrow(|b| b.busy) { return; }
    match what.as_str() {
        "preview" => return preview(),
        "write" => return apply(),
        _ => BULK.with_borrow_mut(|b| {
            match what.as_str() {
                "toggle" => if let Some(f) = b.files.get_mut(index as usize) { f.1 = !f.1; },
                "all" => b.files.iter_mut().for_each(|f| f.1 = index == 1),
                _ => {}
            }
            forget(b);
        }),
    }
    status("Пустые поля не меняются");
    refresh();
}

fn preview() {
    let Some((form, web)) = with(|s| s.window.as_ref().map(|w| (form(w), w.get_bulk_online()))) else { return };
    STOP.store(false, Ordering::Relaxed);
    if !form.year.is_empty() && !(form.year.len() == 4 && form.year.chars().all(|c| c.is_ascii_digit())) {
        return status("Год нужно указать четырьмя цифрами");
    }
    let (files, run) = BULK.with_borrow_mut(|b| {
        forget(b);
        b.busy = true;
        (b.files.clone(), b.run)
    });
    status("Читаю теги…");
    with(|s| if let Some(w) = &s.window { w.set_bulk_searching(web); });
    refresh();
    std::thread::spawn(move || {
        let (mut plan, mut notes, mut number) = (Vec::new(), Vec::new(), 0);
        let total = files.iter().filter(|f| f.1).count();
        let mut errors = 0;
        for (path, on) in &files {
            let mut note = String::new();
            if *on && STOP.load(Ordering::Relaxed) {
                note = "не проверен".into();
            } else if *on {
                number += 1;
                if web {
                    let _ = slint::invoke_from_event_loop(move || status(&format!("Ищу: {number} из {total}")));
                }
                match open(path) {
                    Ok(file) => {
                        let mut change = changes(path, &file, &form, number);
                        let mut remark = "";
                        if web {
                            match online(path, &file, &mut change) {
                                Ok(found) => { errors = 0; if !found { remark = "в интернете не найдено"; } }
                                Err(e) => {
                                    log(&format!("поиск {path:?}: {e}"));
                                    remark = "сервер не ответил";
                                    errors += 1;
                                    // три отказа подряд: дальше спрашивать бесполезно
                                    if errors == 3 { STOP.store(true, Ordering::Relaxed); }
                                }
                            }
                        }
                        note = change.iter().map(|(key, new)| {
                            let label = FIELDS.iter().find(|f| f.0 == *key).map_or("", |f| f.1);
                            let old = current(&file, *key);
                            format!("{label}: {} → {new}", if old.is_empty() { "пусто" } else { old.as_str() })
                        }).collect::<Vec<_>>().join(";  ");
                        if !remark.is_empty() {
                            if !note.is_empty() { note.push_str(";  "); }
                            note.push_str(remark);
                        }
                        if !change.is_empty() { plan.push((path.clone(), change)); }
                    }
                    Err(e) => note = format!("не читается: {e}"),
                }
            }
            notes.push(note);
        }
        let _ = slint::invoke_from_event_loop(move || {
            let count = BULK.with_borrow_mut(|b| {
                b.busy = false;
                if b.run != run { return None; }
                b.notes = notes;
                b.plan = plan;
                Some(b.plan.len())
            });
            with(|s| if let Some(w) = &s.window { w.set_bulk_searching(false); });
            match count {
                Some(0) if STOP.load(Ordering::Relaxed) => status("Поиск остановлен, менять нечего"),
                Some(0) => status("Менять нечего"),
                Some(n) => status(&format!("Изменятся файлы: {n}. Проверьте и нажмите «Записать»")),
                None => {}
            }
            refresh();
        });
    });
}

fn apply() {
    let plan = BULK.with_borrow_mut(|b| {
        b.busy = !b.plan.is_empty();
        std::mem::take(&mut b.plan)
    });
    if plan.is_empty() { return; }
    refresh();
    status("Записываю…");
    std::thread::spawn(move || {
        let total = plan.len();
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        for (i, (path, change)) in plan.into_iter().enumerate() {
            match write(&path, &change) {
                Ok(()) => done.push(path),
                Err(e) => {
                    log(&format!("теги {path:?}: {e}"));
                    failed.push((path, e.to_string()));
                }
            }
            if (i + 1) % 10 == 0 {
                let _ = slint::invoke_from_event_loop(move || status(&format!("Записываю: {} из {total}", i + 1)));
            }
        }
        let _ = slint::invoke_from_event_loop(move || finished(done, failed));
    });
}

fn finished(done: Vec<PathBuf>, failed: Vec<(PathBuf, String)>) {
    BULK.with_borrow_mut(|b| {
        b.busy = false;
        b.run += 1;
        for ((path, _), note) in b.files.iter().zip(b.notes.iter_mut()) {
            if done.contains(path) { *note = format!("записано: {note}"); }
            if let Some((_, e)) = failed.iter().find(|f| f.0 == *path) { *note = format!("не записано: {e}"); }
        }
    });
    index::invalidate(&done);
    for p in &done { forget_covers(Some(p)); }
    with(|s| {
        // играющий файл заменён: открываем заново с того же места
        let Some(p) = s.files.get(s.index).filter(|p| done.contains(p)) else { return };
        s.info = tags::read(p);
        if let Some(paused) = s.audio.as_ref().filter(|(_, pl)| !pl.empty()).map(|(_, pl)| pl.is_paused()) {
            s.resume = Some(position(s));
            s.error = load(s).err();
            if let (true, Some((_, pl))) = (paused, &s.audio) { pl.pause(); }
        }
    });
    status(&if failed.is_empty() { format!("Записано файлов: {}", done.len()) }
        else { format!("Записано: {}, с ошибкой: {}", done.len(), failed.len()) });
    refresh();
    update();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding() {
        assert_eq!(fix_encoding("Êèíî"), "Кино");
        assert_eq!(fix_encoding("T!TERUâ€™FYINAS"), "T!TERU’FYINAS");
        for ok in ["Beyoncé", "Mötley Crüe", "Кино", "Sigur Rós", "é"] { assert_eq!(fix_encoding(ok), ok); }
    }

    #[test]
    fn names() {
        assert_eq!(from_name("01. Kino - Song"), Some(("Kino".into(), "Song".into())));
        assert_eq!(from_name("03 - Kino - Song"), Some(("Kino".into(), "Song".into())));
        assert_eq!(from_name("30 Seconds to Mars - Kings"), Some(("30 Seconds to Mars".into(), "Kings".into())));
        assert_eq!(from_name("Song"), None);
    }

    /// Нужны образцы в /tmp/tags (делаются ffmpeg).
    #[test]
    #[ignore]
    fn writes_files() {
        for entry in std::fs::read_dir("/tmp/tags").unwrap() {
            let path = entry.unwrap().path();
            let title = current(&open(&path).unwrap(), ItemKey::TrackTitle);
            let before = path.metadata().unwrap().modified().unwrap();
            let form = Form { album: "Альбом".into(), genre: "Rock".into(), year: "2020".into(), number: true, ..Form::default() };
            let change = changes(&path, &open(&path).unwrap(), &form, 7);
            write(&path, &change).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            let file = open(&path).unwrap();
            assert_eq!(current(&file, ItemKey::TrackTitle), title, "{path:?}");
            assert!(changes(&path, &file, &form, 7).is_empty(), "{path:?}: {:?}", changes(&path, &file, &form, 7));
            assert_eq!(path.metadata().unwrap().modified().unwrap(), before);
        }
    }
}
