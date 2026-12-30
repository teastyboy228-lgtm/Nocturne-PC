//! Настройки и связь с Windows.
use std::{path::{Path, PathBuf}, time::Duration};

pub fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Nocturne").join(name))
}

pub fn read(name: &str) -> Option<String> {
    std::fs::read_to_string(file(name)?).ok()
}

pub fn write(name: &str, text: String) {
    if let Some(p) = file(name) {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, text);
    }
}

pub fn load_volume() -> f32 {
    read("volume.txt").and_then(|t| t.trim().parse::<f32>().ok()).map_or(1.0, |v| v.clamp(0.0, 1.0))
}

pub fn save_volume(v: f32) { write("volume.txt", v.to_string()); }

pub fn load_mode() -> (bool, u8) {
    let t = read("mode.txt").unwrap_or_default();
    let (shuffle, repeat) = t.trim().split_once(' ').unwrap_or(("false", "0"));
    (shuffle == "true", repeat.parse().unwrap_or(0).min(2))
}

pub fn save_mode(shuffle: bool, repeat: u8) { write("mode.txt", format!("{shuffle} {repeat}")); }

pub fn load_session() -> Option<(PathBuf, Duration)> {
    let t = read("session.txt")?;
    let (secs, path) = t.split_once('\n')?;
    Some((path.into(), Duration::from_secs(secs.parse().ok()?)))
}

pub fn save_session(path: &Path, at: Duration) {
    write("session.txt", format!("{}\n{}", at.as_secs(), path.display()));
}

pub fn load_size() -> Option<(f32, f32)> {
    let t = read("window.txt")?;
    let (w, h) = t.trim().split_once(' ')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

pub fn save_size(w: f32, h: f32) { write("window.txt", format!("{w} {h}")); }

/// Разрешает запущенной копии вывести своё окно вперёд.
pub fn allow_foreground() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Регистрация в HKCU (без прав администратора). Плеер по умолчанию выбирает сам пользователь.
pub fn register() {
    #[cfg(windows)]
    {
        use windows_registry::CURRENT_USER as HKCU;
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.display().to_string();
        let write = || -> windows_registry::Result<()> {
            let id = HKCU.create(r"Software\Classes\Nocturne.mp3")?;
            id.set_string("", "Аудиофайл")?;
            id.create("DefaultIcon")?.set_string("", &format!("\"{exe}\",0"))?;
            id.create(r"shell\open\command")?.set_string("", &format!("\"{exe}\" \"%1\""))?;
            let caps = HKCU.create(r"Software\Nocturne\Capabilities")?;
            caps.set_string("ApplicationName", "Nocturne")?;
            caps.set_string("ApplicationDescription", "Лёгкий музыкальный плеер")?;
            let types = caps.create("FileAssociations")?;
            for ext in crate::EXT {
                HKCU.create(format!(r"Software\Classes\.{ext}\OpenWithProgids"))?.set_string("Nocturne.mp3", "")?;
                types.set_string(format!(".{ext}"), "Nocturne.mp3")?;
            }
            HKCU.create(r"Software\RegisteredApplications")?.set_string("Nocturne", r"Software\Nocturne\Capabilities")
        };
        if write().is_ok() {
            let _ = std::process::Command::new("explorer.exe").arg("ms-settings:defaultapps?registeredAppUser=Nocturne").spawn();
        }
    }
}

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart() -> bool {
    #[cfg(windows)]
    return windows_registry::CURRENT_USER.open(RUN).and_then(|k| k.get_string("Nocturne")).is_ok();
    #[cfg(not(windows))]
    false
}

pub fn set_autostart(on: bool) {
    #[cfg(windows)]
    {
        let (Ok(key), Ok(exe)) = (windows_registry::CURRENT_USER.create(RUN), std::env::current_exe()) else { return };
        let _ = if on {
            key.set_string("Nocturne", &format!("\"{}\" --tray", exe.display()))
        } else {
            key.remove_value("Nocturne")
        };
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// Тема, акцент и компактный режим.
pub fn load_look() -> (i32, i32, bool) {
    let t = read("look.txt").unwrap_or_default();
    let mut v = t.split_whitespace().map(|x| x.parse::<i32>().unwrap_or(0));
    let mode = v.next().unwrap_or(0).clamp(0, 2);
    let pick = v.next().unwrap_or(0).clamp(0, 16);
    (mode, pick, v.next() == Some(1))
}

pub fn save_look(mode: i32, pick: i32, compact: bool) {
    write("look.txt", format!("{mode} {pick} {}", compact as i32));
}

#[derive(Clone, Copy, Default)]
pub struct Options { pub start: bool, pub top: bool, pub tray: bool, pub click: bool, pub mini: bool }

pub fn load_options() -> Options {
    // по умолчанию включён только трей
    let t = read("options.txt").unwrap_or_else(|| "0 0 1 0 0".into());
    let v: Vec<bool> = t.split_whitespace().map(|x| x == "1").collect();
    let get = |i: usize| v.get(i).copied().unwrap_or(false);
    Options { start: get(0), top: get(1), tray: get(2), click: get(3), mini: get(4) }
}

pub fn save_options(o: Options) {
    let v = [o.start, o.top, o.tray, o.click, o.mini].map(|b| if b { "1" } else { "0" });
    write("options.txt", v.join(" "));
}

/// Открывает адрес в браузере по умолчанию.
pub fn browse(url: &str) {
    // штатный вызов Windows: запуск посторонних программ антивирусы считают подозрительным
    #[cfg(windows)]
    {
        use windows::{Foundation::Uri, System::Launcher, core::HSTRING};
        if let Ok(uri) = Uri::CreateUri(&HSTRING::from(url)) { let _ = Launcher::LaunchUriAsync(&uri); }
    }
    #[cfg(not(windows))]
    let _ = url;
}

/// Открывает Проводник с выделенным файлом.
pub fn reveal(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}
