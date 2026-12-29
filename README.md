# Nocturne для Windows

Лёгкий mp3-плеер на Rust и Slint.

## Сборка

Нужны Rust (rustup.rs) и Visual Studio Build Tools с компонентом C++.

    cargo build --release

## Управление

Оценки и умные плейлисты хранятся в %APPDATA%\Nocturne (ratings.txt, папка smart).

Клавиша [ (или «х»): метки повтора A–B. Скорость и повтор есть в меню «⋮» на нижней панели.

Правая кнопка по треку (список, очередь, «Далее»): играть следующим, в конец очереди, плейлисты, теги, папка, удаление в корзину.

Форматы: mp3, flac, m4a, ogg, wav. Пробел — пауза, ← → — перемотка на 5 с, ↑ ↓ — громкость. Медиаклавиши работают и из трея.
Плеером по умолчанию приложение назначается через меню значка в трее.

## Установка

    powershell -ExecutionPolicy Bypass -File .\install.ps1

Удаление: uninstall.ps1.

## Код

- `ui/` — интерфейс (Slint)
- `src/playback.rs` — воспроизведение, `src/views.rs` — экраны и действия
- `src/library.rs`, `home.rs` — списки и главная; `fx.rs` — звук; `system.rs`, `media.rs` — Windows
