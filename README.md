# Nocturne для Windows

Лёгкий mp3-плеер на Rust и Slint.

## Сборка

Нужны Rust (rustup.rs) и Visual Studio Build Tools с компонентом C++.

    cargo build --release

## Управление

Форматы: mp3, flac, m4a, ogg, wav. Пробел — пауза, ← → — перемотка на 5 с, ↑ ↓ — громкость. Медиаклавиши работают и из трея.
Плеером по умолчанию приложение назначается через меню значка в трее.

## Установка

    powershell -ExecutionPolicy Bypass -File .\install.ps1

Удаление: uninstall.ps1.
