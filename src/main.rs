#![windows_subsystem = "windows"]

mod fx;
mod home;
mod library;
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
    import { ListView, LineEdit, Palette } from "std-widgets.slint";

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
    struct Item { name: string, key: string }
    struct Card { name: string, sub: string, cover: image, key: string, badge: string }

    component Btn inherits Rectangle {
        in property <string> text;
        in property <bool> main;
        callback clicked();
        height: 34px;
        min-width: t.preferred-width + 20px;
        border-radius: 17px;
        background: main ? Th.accent : area.has-hover ? Th.selected : Th.surface;
        t := Text { text: root.text; color: main ? Th.on-accent : Th.text; }
        area := TouchArea { clicked => { root.clicked(); } }
    }
    component Line inherits Rectangle {
        in property <string> text;
        in property <bool> active;
        callback clicked();
        height: 32px;
        border-radius: 8px;
        background: active ? Th.selected : a.has-hover ? Th.surface : transparent;
        Text { x: 10px; width: parent.width - 20px; height: 100%; vertical-alignment: center; overflow: elide; text: root.text; color: root.active ? Th.text : Th.dim; }
        a := TouchArea { clicked => { root.clicked(); } }
    }
    component Icon inherits Rectangle {
        in property <string> shape;
        in property <color> ink: Th.text;
        callback clicked();
        width: 36px; height: 36px; border-radius: 18px;
        Path { width: 14px; height: 14px; viewbox-width: 14; viewbox-height: 14; commands: shape; fill: ink; }
        TouchArea { clicked => { root.clicked(); } }
    }
    component Slide inherits Rectangle {
        in property <float> value;
        callback set(float);
        height: 16px;
        Rectangle { height: 4px; border-radius: 2px; background: Th.selected;
            Rectangle { x: 0; width: parent.width * value; border-radius: 2px; background: Th.accent; } }
        t := TouchArea { clicked => { set(self.mouse-x / self.width); } }
    }

    component Shelf inherits Rectangle {
        in property <string> title;
        in property <[Card]> cards;
        callback play(string); callback pin(string);
        height: cards.length == 0 ? 0px : 238px;
        visible: cards.length > 0;
        Text { x: 0; y: 0; text: title; color: Th.text; font-size: 20px; font-weight: 700; }
        Icon { x: parent.width - 76px; y: 0; shape: "M 10 0 L 12 2 L 7 7 L 12 12 L 10 14 L 3 7 Z"; clicked => { f.content-x = min(0px, f.content-x + f.width * 0.8); } }
        Icon { x: parent.width - 36px; y: 0; shape: "M 4 0 L 11 7 L 4 14 L 2 12 L 7 7 L 2 2 Z"; clicked => { f.content-x = max(min(0px, f.width - f.content-width), f.content-x - f.width * 0.8); } }
        f := Flickable {
            x: 0; y: 40px; width: parent.width; height: 194px;
            content-width: cards.length * 162px;
            for c[i] in cards: ContextMenuArea {
                x: i * 162px; y: 0; width: 150px; height: 194px;
                Menu { MenuItem { title: "Закрепить / открепить"; activated => { root.pin(c.key); } } }
                Rectangle { x: 0; y: 0; width: 150px; height: 150px; border-radius: 10px; clip: true; background: Th.surface;
                    Image { width: 100%; height: 100%; source: c.cover; image-fit: ImageFit.cover; }
                    // рамка микса: полосы сверху и снизу с крупным номером
                    if c.badge != "": Rectangle { x: 0; y: 0; width: 100%; height: 22px; background: Th.accent.with-alpha(0.55); }
                    if c.badge != "": Rectangle { x: 0; y: parent.height - self.height; width: 100%; height: 36px; background: Th.accent.with-alpha(0.9);
                        Text { x: 8px; width: parent.width - 16px; height: 100%; vertical-alignment: center; text: c.badge; color: Th.on-accent; font-size: 17px; font-weight: 700; overflow: elide; } } }
                Text { x: 0; y: 156px; width: 150px; text: c.name; color: Th.text; overflow: elide; }
                Text { x: 0; y: 175px; width: 150px; text: c.sub; color: Th.dim; font-size: 11px; overflow: elide; }
                TouchArea { clicked => { root.play(c.key); } }
            }
        }
    }

    component Setting inherits Rectangle {
        in property <string> title;
        in property <string> info;
        in property <bool> on;
        callback clicked();
        height: 64px; border-radius: 10px; background: Th.surface;
        HorizontalLayout {
            padding: 14px; spacing: 12px;
            VerticalLayout { alignment: center; spacing: 4px; horizontal-stretch: 1;
                Text { text: title; color: Th.text; font-weight: 700; overflow: elide; }
                Text { text: info; color: Th.dim; font-size: 11px; overflow: elide; } }
            VerticalLayout { alignment: center;
                Rectangle { width: 42px; height: 22px; border-radius: 11px; background: on ? Th.accent : Th.selected;
                    Rectangle { x: on ? 22px : 2px; y: 2px; width: 18px; height: 18px; border-radius: 9px; background: #ffffff; } } }
        }
        TouchArea { clicked => { root.clicked(); } }
    }

    export component Main inherits Window {
        in property <bool> o-start;
        in property <bool> o-top;
        in property <bool> o-tray;
        in property <bool> o-click;
        in property <bool> o-mini;
        in property <bool> o-auto;
        callback option(string);
        in-out property <int> settings: -1; // -1: настройки закрыты
        always-on-top: o-top || (compact && o-mini);
        title: "Nocturne";
        icon: @image-url("icon.png");
        preferred-width: 1200px; preferred-height: 720px;
        min-width: compact ? 740px : 900px;
        min-height: compact ? 96px : 480px;
        background: Th.bg;
        forward-focus: keys;
        in property <string> track: "Файл не выбран";
        in property <string> artist;
        in property <image> cover;
        in property <string> time;
        in property <float> progress;
        in property <float> volume;
        in property <bool> playing;
        in property <bool> starred;
        in property <bool> shuffle;
        in property <int> repeat;
        in property <string> source;
        in property <string> view-key;
        in property <bool> in-lib;
        in property <string> view-title;
        in property <[Row]> rows;
        in property <[Row]> queue;
        in property <[Card]> mixes;
        in property <[Card]> again;
        in property <[Card]> stale;
        in property <[Card]> lists;
        callback play-key(string); callback pin(string); callback pin-row(int, bool);
        in property <[Item]> folders;
        in property <[Item]> playlists;
        in property <int> current;
        in property <int> current-row;
        in property <bool> compact;
        in-out property <bool> look-open;
        property <bool> queue-open: true;
        property <bool> confirm;
        property <bool> light: Th.light;
        callback open(); callback prev(); callback toggle(); callback next(); callback seek(float);
        callback set-volume(float); callback nudge(int); callback pick(int);
        callback open-view(string); callback play-item(int); 
        callback search(string); callback toggle-shuffle(); callback cycle-repeat();
        callback lib(string, string);
        in property <int> eq;
        in property <bool> rg;
        in property <int> fade;
        callback sound(string, int);
        in-out property <string> edit-title;
        in-out property <string> edit-artist;
        in-out property <string> edit-album;
        in property <string> edit-status;
        callback save-tags(); callback look-changed(); callback look-toggled(); callback toggle-compact();
        changed view-key => { confirm = false; }
        init => { Palette.color-scheme = light ? ColorScheme.light : ColorScheme.dark; }
        changed light => { Palette.color-scheme = light ? ColorScheme.light : ColorScheme.dark; }
        keys := FocusScope {
            width: 0;
            key-pressed(e) => {
                if e.text == Key.Escape { settings = -1; return accept; }
                if e.text == " " { toggle(); return accept; }
                if e.text == Key.LeftArrow { nudge(-5); return accept; }
                if e.text == Key.RightArrow { nudge(5); return accept; }
                if e.text == Key.UpArrow { set-volume(volume + 0.05); return accept; }
                if e.text == Key.DownArrow { set-volume(volume - 0.05); return accept; }
                reject
            }
        }
        VerticalLayout {
            if !compact: HorizontalLayout {
                vertical-stretch: 1;
                Flickable {
                    width: 200px;
                    VerticalLayout { padding: 10px; spacing: 4px; alignment: start;
                    Text { text: "Nocturne"; color: Th.text; font-size: 22px; font-weight: 700; height: 40px; }
                    Line { text: "Главная"; active: view-key == "home"; clicked => { open-view("home"); } }
                    Line { text: "Библиотека"; active: in-lib; clicked => { open-view("all"); } }
                    Text { text: "ПЛЕЙЛИСТЫ"; color: Th.dim; font-size: 11px; height: 28px; vertical-alignment: bottom; }
                    for p in playlists: ContextMenuArea {
                        height: 32px;
                        Menu { MenuItem { title: "Закрепить / открепить"; activated => { root.pin("p:" + p.key); } } }
                        Line { text: p.name; active: view-key == p.key; clicked => { open-view(p.key); } }
                    }
                    Line { text: "Открыть файл…"; clicked => { open(); } }
                    Line { text: "Теги трека"; active: view-key == "tags"; clicked => { open-view("tags"); } }
                                        Line { text: "Настройки"; active: settings >= 0; clicked => { settings = 0; } }
                } }
                VerticalLayout {
                    padding: 14px; spacing: 10px; horizontal-stretch: 1;
                    HorizontalLayout {
                        spacing: 8px;
                        LineEdit { enabled: view-key != "home" && view-key != "look" && view-key != "sound" && view-key != "tags"; placeholder-text: "Поиск в списке"; edited(t) => { search(t); } }
                    }
                    HorizontalLayout {
                        spacing: 8px;
                        Text { text: view-title; color: Th.text; font-size: 24px; font-weight: 700; horizontal-stretch: 1; overflow: elide; }
                        if view-key.character-count > 4 && view-key != "history": Btn {
                            text: confirm ? "Точно убрать?" : "Убрать";
                            clicked => { if confirm { lib("remove", view-key); } confirm = !confirm; }
                        }
                    }
                    if in-lib: Flickable {
                        height: 34px;
                        content-width: max(self.width, sections.preferred-width);
                        sections := HorizontalLayout { spacing: 6px; alignment: start;
                            for t in [{ name: "Все треки", key: "all" }, { name: "Избранное", key: "fav" }, { name: "История", key: "history" },
                                      { name: "Часто слушаю", key: "top" }, { name: "Давно не слушал", key: "old" }, { name: "Новое", key: "new" }]:
                                Btn { text: t.name; main: view-key == t.key; clicked => { open-view(t.key); } }
                        }
                    }
                    if in-lib: Flickable {
                        height: 34px;
                        content-width: max(self.width, dirs.preferred-width);
                        dirs := HorizontalLayout { spacing: 6px; alignment: start;
                            for f in folders: Btn { text: f.name; main: view-key == f.key; clicked => { open-view(f.key); } }
                            Btn { text: "+ Папка"; clicked => { lib("add-folder", ""); } }
                        }
                    }
                    if view-key == "tags": VerticalLayout {
                        spacing: 8px; alignment: start;
                        Text { text: "Название"; color: Th.dim; }
                        LineEdit { text <=> root.edit-title; }
                        Text { text: "Исполнитель"; color: Th.dim; }
                        LineEdit { text <=> root.edit-artist; }
                        Text { text: "Альбом"; color: Th.dim; }
                        LineEdit { text <=> root.edit-album; }
                        HorizontalLayout { alignment: start; Btn { text: "Сохранить в файл"; main: true; clicked => { save-tags(); } } }
                        Text { text: edit-status; color: Th.dim; wrap: word-wrap; }
                    }
                    if view-key == "home": Flickable {
                        VerticalLayout { spacing: 16px; alignment: start;
                            Shelf { title: "Миксы для вас"; cards: mixes; play(k) => { play-key(k); } pin(k) => { root.pin(k); } }
                            Shelf { title: "Послушать снова"; cards: again; play(k) => { play-key(k); } pin(k) => { root.pin(k); } }
                            Shelf { title: "Давно не слушали"; cards: stale; play(k) => { play-key(k); } pin(k) => { root.pin(k); } }
                            Shelf { title: "Плейлисты"; cards: lists; play(k) => { play-key(k); } pin(k) => { root.pin(k); } }
                        }
                    }
                    if view-key != "home" && view-key != "look" && view-key != "sound" && view-key != "tags": ListView {
                        for item in rows: ContextMenuArea {
                            height: 32px;
                            Menu {
                                MenuItem { title: "Закрепить трек"; activated => { pin-row(item.id, false); } }
                                MenuItem { title: "Закрепить альбом"; activated => { pin-row(item.id, true); } }
                            }
                            Line { text: item.name; clicked => { keys.focus(); play-item(item.id); } }
                        }
                    }
                }
                Rectangle {
                    width: queue-open ? 290px : 0px;
                    visible: queue-open;
                    clip: true;
                    VerticalLayout {
                        padding: 10px; spacing: 8px;
                        Text { text: "Далее"; color: Th.text; font-size: 18px; font-weight: 700; }
                        Text { text: source; color: Th.dim; font-size: 11px; }
                        list := ListView {
                            property <int> cur: root.current-row;
                            function scroll() { self.content-y = min(0px, max(self.visible-height - self.content-height, self.visible-height / 2 - self.cur * 32px)); }
                            changed cur => { self.scroll(); }
                            changed visible-height => { self.scroll(); }
                            for item in queue: Line { text: item.name; active: item.id == current; clicked => { keys.focus(); pick(item.id); } }
                        }
                        name := LineEdit { placeholder-text: "Название плейлиста"; }
                        HorizontalLayout {
                            spacing: 6px;
                            Btn { text: "Сохранить очередь"; clicked => { lib("save", name.text); } }
                            Btn { text: "+ трек"; clicked => { lib("append", name.text); } }
                        }
                    }
                }
            }
            Rectangle {
                height: 96px; background: Th.surface;
                HorizontalLayout {
                    padding: 14px; spacing: 12px;
                    Rectangle { width: 68px; height: 68px; border-radius: 8px; clip: true; background: Th.selected;
                        Image { width: 100%; height: 100%; source: cover; image-fit: ImageFit.cover; } }
                    VerticalLayout {
                        width: compact ? 150px : 230px; alignment: center; spacing: 4px;
                        Text { text: track; color: Th.text; overflow: elide; }
                        Text { text: artist; color: Th.dim; overflow: elide; }
                    }
                    VerticalLayout { alignment: center; Text { text: starred ? "♥" : "♡"; font-size: 22px; color: starred ? Th.accent : Th.dim; TouchArea { clicked => { lib("star", ""); } } } }
                    VerticalLayout {
                        horizontal-stretch: 1; alignment: center;
                        HorizontalLayout {
                            alignment: center; spacing: 6px;
                            Btn { background: self.main ? Th.accent : Th.selected; text: "Перемешать"; main: shuffle; clicked => { toggle-shuffle(); } }
                            Icon { shape: "M 0 0 H 3 V 14 H 0 Z M 14 0 V 14 L 4 7 Z"; clicked => { prev(); } }
                            Icon { background: Th.accent; ink: Th.on-accent; shape: playing ? "M 1 0 H 5 V 14 H 1 Z M 9 0 H 13 V 14 H 9 Z" : "M 2 0 L 14 7 L 2 14 Z"; clicked => { toggle(); } }
                            Icon { shape: "M 0 0 L 10 7 L 0 14 Z M 11 0 H 14 V 14 H 11 Z"; clicked => { next(); } }
                            Btn { background: self.main ? Th.accent : Th.selected; text: repeat == 0 ? "Повтор" : repeat == 1 ? "Повтор: все" : "Повтор: 1"; main: repeat != 0; clicked => { cycle-repeat(); } }
                        }
                        Slide { value: progress; set(v) => { seek(v); } }
                        Text { text: time; color: Th.dim; font-size: 11px; horizontal-alignment: center; }
                    }
                    if !compact: VerticalLayout { width: 110px; alignment: center; Slide { value: volume; set(v) => { set-volume(v); } } }
                    if !compact: VerticalLayout { alignment: center; Btn { background: self.main ? Th.accent : Th.selected; text: "Очередь"; main: queue-open; clicked => { queue-open = !queue-open; } } }
                    VerticalLayout { alignment: center; Btn { background: self.main ? Th.accent : Th.selected; text: compact ? "Развернуть" : "Мини"; clicked => { toggle-compact(); } } }
                }
            }
        }
        if settings >= 0 && !compact: Rectangle {
            background: #000000a0;
            TouchArea { clicked => { settings = -1; } }
            Rectangle {
                width: min(860px, parent.width - 60px); height: parent.height - 60px;
                border-radius: 14px; background: Th.bg; border-width: 1px; border-color: Th.selected; clip: true;
                TouchArea { }
                HorizontalLayout {
                    VerticalLayout { width: 190px; padding: 10px; spacing: 4px; alignment: start;
                        Text { text: "Настройки"; color: Th.text; font-size: 18px; font-weight: 700; height: 36px; }
                        for label[i] in ["Общие", "Темы", "Мини-плеер", "Звук", "Клавиши", "О приложении"]:
                            Line { text: label; active: settings == i; clicked => { settings = i; } }
                    }
                    VerticalLayout { padding: 18px; spacing: 10px; horizontal-stretch: 1;
                        HorizontalLayout { alignment: end; Icon { background: Th.surface; shape: "M 1 0 L 7 6 L 13 0 L 14 1 L 8 7 L 14 13 L 13 14 L 7 8 L 1 14 L 0 13 L 6 7 L 0 1 Z"; clicked => { settings = -1; keys.focus(); } } }
                        if settings == 0: VerticalLayout { spacing: 8px; alignment: start;
                            Setting { title: "Открывать все треки при запуске"; info: "Иначе открывается главная"; on: o-start; clicked => { option("start"); } }
                            Setting { title: "Поверх всех окон"; info: "Окно не перекрывается другими"; on: o-top; clicked => { option("top"); } }
                            Setting { title: "Сворачивать в трей"; info: "Кнопка закрытия скрывает окно, музыка играет"; on: o-tray; clicked => { option("tray"); } }
                            Setting { title: "Щелчок по значку: пауза"; info: "Иначе щелчок открывает окно"; on: o-click; clicked => { option("click"); } }
                            Setting { title: "Запускать вместе с Windows"; info: "Сразу в трее, без окна"; on: o-auto; clicked => { option("auto"); } }
                        }
                        if settings == 1: VerticalLayout { spacing: 12px; alignment: start;
                            HorizontalLayout { spacing: 6px; alignment: start;
                                for label[i] in ["Nocturne", "Чёрная", "Светлая"]: Btn { text: label; main: Th.mode == i; clicked => { Th.mode = i; look-changed(); } } }
                            HorizontalLayout { spacing: 4px; alignment: start;
                                for c[i] in Th.colors: Rectangle {
                                    width: 22px; height: 22px; border-radius: 11px; background: c;
                                    border-width: Th.pick == i ? 3px : 1px; border-color: Th.text;
                                    TouchArea { clicked => { Th.pick = i; look-changed(); } } } }
                        }
                        if settings == 2: VerticalLayout { spacing: 8px; alignment: start;
                            Setting { title: "Мини-плеер поверх окон"; info: "Действует только в мини-режиме"; on: o-mini; clicked => { option("mini"); } }
                        }
                        if settings == 3: VerticalLayout { spacing: 10px; alignment: start;
                            Text { text: "Эквалайзер"; color: Th.dim; }
                            HorizontalLayout { spacing: 6px; alignment: start;
                                for label[i] in ["Выкл", "Бас", "Вокал", "Рок", "Верха"]: Btn { text: label; main: eq == i; clicked => { sound("eq", i); } } }
                            Text { text: "Кроссфейд"; color: Th.dim; }
                            HorizontalLayout { spacing: 6px; alignment: start;
                                for v in [0, 3, 6, 10]: Btn { text: v == 0 ? "Выкл" : v + " с"; main: fade == v; clicked => { sound("fade", v); } } }
                            Setting { title: "ReplayGain"; info: "Выравнивать громкость по тегам трека"; on: rg; clicked => { sound("rg", rg ? 0 : 1); } }
                        }
                        if settings == 4: VerticalLayout { spacing: 8px; alignment: start;
                            for line in ["Пробел: играть или пауза", "← →: перемотка на 5 секунд", "↑ ↓: громкость", "Esc: закрыть настройки", "Медиаклавиши работают и из трея"]:
                                Text { text: line; color: Th.text; }
                        }
                        if settings == 5: VerticalLayout { spacing: 8px; alignment: start;
                            Text { text: "Nocturne для Windows"; color: Th.text; font-size: 18px; }
                            Text { text: "Лёгкий музыкальный плеер на Rust и Slint"; color: Th.dim; }
                        }
                    }
                }
            }
        }
    }

    export component Tray inherits SystemTrayIcon {
        icon: @image-url("icon.png");
        tooltip: "Nocturne";
        callback show(); callback toggle(); callback next(); callback register(); callback quit(); callback tapped();
        in property <bool> autostart;
        callback toggle-autostart();
        clicked => { tapped(); }
        Menu {
            MenuItem { title: "Открыть окно"; activated => { show(); } }
            MenuItem { title: "Играть / пауза"; activated => { toggle(); } }
            MenuItem { title: "Следующий трек"; activated => { next(); } }
            MenuItem { title: "Сделать плеером по умолчанию"; activated => { register(); } }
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
    favs: Vec<PathBuf>,
    view: String,
    view_items: Vec<PathBuf>,
    mixes: Vec<home::Mix>,
    stale: Vec<PathBuf>, // «давно не слушали»: один раз за запуск
    last_album: Option<String>,
    counted: Option<PathBuf>,    // уже учтён в статистике
    edit_path: Option<PathBuf>,  // файл, открытый в редакторе тегов
    opt: system::Options,
    sound: fx::Sound,
    fading: Option<Player>, // уходящий трек при кроссфейде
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

/// Файл из командной строки или диалога: очередь = все mp3 из той же папки.
fn open(path: PathBuf) {
    open_queue(path);
    start();
}

fn open_queue(path: PathBuf) {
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

fn start() {
    with(|s| s.counted = None);
    with(|s| {
        s.error = load(s).err();
        save_session(s);
        if let (None, Some(p)) = (&s.error, s.files.get(s.index)) { library::remember(p); }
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
    if s.fading.as_ref().is_some_and(|p| p.empty()) { s.fading = None; }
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
    } else if player.len() == 1 && !s.total.is_zero() && s.total.saturating_sub(s.offset + player.get_pos()) < Duration::from_secs(5) {
        let Some(i) = auto_next(s) else { return };
        let Some(source) = File::open(&s.files[i]).ok().and_then(|f| Decoder::try_from(f).ok()) else { return };
        s.next = Some((i, source.total_duration().unwrap_or_default()));
        let total = source.total_duration().unwrap_or_default();
        player.append(fx::wrap(source, &s.files[i], s.sound, Duration::ZERO, total));
    }
}

/// Следующий трек запускается вторым плеером, пока текущий затухает.
fn crossfade(s: &mut State) {
    let fade = Duration::from_secs(s.sound.fade as u64);
    if s.total <= fade * 2 || s.total.saturating_sub(position(s)) > fade { return; }
    let Some(i) = auto_next(s) else { return };
    let Some(source) = File::open(&s.files[i]).ok().and_then(|f| Decoder::try_from(f).ok()) else { return };
    let total = source.total_duration().unwrap_or_default();
    let Some((sink, player)) = &mut s.audio else { return };
    let new = Player::connect_new(sink.mixer());
    new.set_volume(gain(s.volume));
    new.append(fx::wrap(source, &s.files[i], s.sound, Duration::ZERO, total).fade_in(fade));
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

fn source_title(key: &str) -> String {
    match key {
        "" => String::new(),
        "home" => "Главная".into(),
        "look" => "Оформление".into(),
        "sound" => "Звук".into(),
        "tags" => "Теги трека".into(),
        "top" => "Часто слушаю".into(),
        "old" => "Давно не слушал".into(),
        "new" => "Новое".into(),
        "all" => "Все треки".into(),
        "fav" => "Избранное".into(),
        "history" => "История".into(),
        k => Path::new(k.trim_start_matches("dir:")).file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    }
}

fn stem(p: &Path) -> slint::SharedString {
    p.file_stem().unwrap_or_default().to_string_lossy().as_ref().into()
}

fn model<T: Clone + 'static>(v: Vec<T>) -> slint::ModelRc<T> {
    Rc::new(VecModel::from(v)).into()
}

fn show_sidebar(w: &Main) {
    w.set_folders(model(library::list("folders.txt").iter()
        .map(|d| Item { name: stem(d), key: format!("dir:{}", d.display()).into() }).collect()));
    w.set_playlists(model(library::playlists().into_iter()
        .filter_map(|n| Some(Item { key: library::playlist_file(&n)?.into(), name: n.into() })).collect()));
}

fn fill_view(s: &State) {
    let Some(w) = &s.window else { return };
    let stats = if s.view == "top" { library::stats() } else { Default::default() };
    w.set_rows(model(s.view_items.iter().enumerate()
        .map(|(id, p)| {
            let name = match (s.view == "top").then(|| stats.get(p)).flatten() {
                Some(v) => format!("{}  ·  {}×", stem(p), v.0).into(),
                None => stem(p),
            };
            Row { name, id: id as i32 }
        })
        .filter(|r| r.name.to_lowercase().contains(&s.query))
        .collect()));
}

/// Только показывает список: очередь и воспроизведение не меняются.
fn open_view(key: String) {
    with(|s| {
        s.view = key;
        let home = s.view == "home";
        if s.view == "tags" {
            s.edit_path = s.files.get(s.index).cloned();
            if let (Some(w), Some(p)) = (&s.window, &s.edit_path) {
                let [title, artist, album] = tags::fields(p);
                w.set_edit_title(title.into());
                w.set_edit_artist(artist.into());
                w.set_edit_album(album.into());
                w.set_edit_status(p.display().to_string().into());
            }
        }
        s.view_items = if home || matches!(s.view.as_str(), "look" | "sound" | "tags") { Vec::new() } else { library::tracks(&s.view) };
        fill_view(s);
        let Some(w) = &s.window else { return };
        if home { show_home(s); }
        let Some(w) = &s.window else { return };
        w.set_view_title(source_title(&s.view).into());
        w.set_view_key(s.view.as_str().into());
        w.set_in_lib(matches!(s.view.as_str(), "all" | "fav" | "history" | "top" | "old" | "new") || s.view.starts_with("dir:"));
    });
}

/// Щелчок по треку: показанный список становится очередью.
fn card(key: String, favs_mix: &[home::Mix]) -> Option<Card> {
    let (kind, rest) = key.split_once(':')?;
    let badge = match kind {
        "m" => match rest.parse::<usize>() { Ok(0) => "Супермикс".into(), Ok(i) => format!("Мой микс {i:02}"), Err(_) => String::new() },
        _ => String::new(),
    };
    let (name, sub, first) = match kind {
        "m" => { let m = favs_mix.get(rest.parse::<usize>().ok()?)?; (m.name.clone(), m.artists.clone(), m.cover.clone()) }
        _ => {
            let first = home::tracks(&key).first()?.clone();
            match kind {
                "p" => (source_title(rest), "Плейлист".into(), first),
                "a" => (rest.split_once('|')?.1.into(), "Альбом".into(), first),
                _ => (stem(&first).into(), "Трек".into(), first),
            }
        }
    };
    let sub = if home::pins().contains(&key) { format!("Закреплено · {sub}") } else { sub };
    Some(Card { name: name.into(), sub: sub.into(), cover: tags::cover(&first), key: key.into(), badge: badge.into() })
}

fn show_home(s: &mut State) {
    if s.mixes.is_empty() { s.mixes = home::mixes(&s.favs); }
    if s.stale.is_empty() {
        s.stale = library::tracks("old");
        s.stale.truncate(10);
    }
    let Some(w) = &s.window else { return };
    let cards = |keys: Vec<String>| model(keys.into_iter().filter_map(|k| card(k, &s.mixes)).collect());
    w.set_mixes(cards((0..s.mixes.len()).map(|i| format!("m:{i}")).collect()));
    w.set_again(cards(home::again()));
    w.set_stale(cards(s.stale.iter().map(|p| format!("t:{}", p.display())).collect()));
    w.set_lists(cards(library::playlists().iter().filter_map(|n| Some(format!("p:{}", library::playlist_file(n)?))).collect()));
}

/// Запуск карточки с главной.
fn play_key(key: String) {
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

fn pin(key: String) {
    home::toggle_pin(&key);
    with(|s| if s.view == "home" { show_home(s) });
}

fn pin_row(id: i32, album: bool) {
    let Some(path) = with(|s| s.view_items.get(id as usize).cloned()) else { return };
    let key = if album { home::album_key(&path) } else { Some(format!("t:{}", path.display())) };
    if let Some(k) = key { if !home::pins().contains(&k) { pin(k); } }
}

fn play_from(index: i32) {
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

fn sound(key: slint::SharedString, v: i32) {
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

fn option(key: &str) {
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

fn save_tags() {
    with(|s| {
        let (Some(w), Some(p)) = (&s.window, &s.edit_path) else { return };
        let values = [w.get_edit_title(), w.get_edit_artist(), w.get_edit_album()].map(|v| v.to_string());
        match tags::write(p, values) {
            Ok(()) => w.set_edit_status("Сохранено".into()),
            Err(e) => w.set_edit_status(format!("Не сохранено: {e}").into()),
        }
        if s.files.get(s.index) == Some(p) { s.info = tags::read(p); }
    });
    update();
}

fn lib(action: slint::SharedString, arg: slint::SharedString) {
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
            open_view(format!("dir:{}", dir.display()));
        }
        "remove" => {
            if let Some(dir) = arg.strip_prefix("dir:") {
                let mut folders = library::list("folders.txt");
                folders.retain(|d| d != Path::new(dir));
                library::save("folders.txt", &folders);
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
        _ => {}
    }
    with(|s| if let Some(w) = &s.window { show_sidebar(w); });
    update();
}

fn save_look() {
    with(|s| {
        let Some(w) = &s.window else { return };
        let th = w.global::<Th>();
        system::save_look(th.get_mode(), th.get_pick(), s.compact);
    });
}

fn set_size(w: &Main, width: f32, height: f32) {
    let win = w.window();
    win.set_maximized(false);
    win.set_size(slint::LogicalSize::new(width, height));
}

fn toggle_compact() {
    with(|s| {
        s.compact = !s.compact;
        let Some(w) = &s.window else { return };
        w.set_compact(s.compact);
        let (width, height) = if s.compact { (760.0, 96.0) } else { (1200.0, 720.0) };
        // размер меняем после пересчёта ограничений окна
        Timer::single_shot(Duration::from_millis(50), move || with(|s| if let Some(w) = &s.window { set_size(w, width, height) }));
    });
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
        fill_view(s);
    });
}

fn toggle() {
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
        w.set_o_start(s.opt.start);
        w.set_o_top(s.opt.top);
        w.set_o_tray(s.opt.tray);
        w.set_o_click(s.opt.click);
        w.set_o_mini(s.opt.mini);
        w.set_o_auto(system::autostart());
        w.set_shuffle(s.shuffle);
        w.set_eq(s.sound.eq);
        w.set_rg(s.sound.rg);
        w.set_fade(s.sound.fade);
        w.set_starred(s.files.get(s.index).is_some_and(|p| s.favs.contains(p)));
        w.set_source(source_title(&s.source).into());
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
            Some(Row { name: name.as_ref().into(), id: id as i32 })
        })
        .collect();
    w.set_queue(Rc::new(VecModel::from(rows)).into());
}

fn save_session(s: &State) {
    system::write("source.txt", s.source.clone());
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

fn tick() {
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
        w.on_lib(lib);
        w.on_sound(sound);
        w.on_save_tags(save_tags);
        w.on_option(|k| option(&k));
        w.on_open_view(|k| open_view(k.to_string()));
        w.on_play_item(play_from);
        w.on_play_key(|k| play_key(k.to_string()));
        w.on_pin(|k| pin(k.to_string()));
        w.on_pin_row(pin_row);
        show_sidebar(&w);
        let (mode, pick, compact) = system::load_look();
        w.global::<Th>().set_mode(mode);
        w.global::<Th>().set_pick(pick);
        w.set_compact(compact);
        with(|s| s.compact = compact);
        w.on_look_changed(save_look);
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
            Timer::single_shot(Duration::ZERO, || drop(with(|s| s.window.take())));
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
    slint::run_event_loop_until_quit()?;
    drop(tray);
    shutdown()
}
