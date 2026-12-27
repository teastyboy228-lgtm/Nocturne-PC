//! Настройки и связь с Windows.
use std::{path::{Path, PathBuf}, time::Duration};

fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Nocturne").join(name))
}

fn read(name: &str) -> Option<String> {
    std::fs::read_to_string(file(name)?).ok()
}

fn write(name: &str, text: String) {
    if let Some(p) = file(name) {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, text);
    }
}

pub fn load_volume() -> f32 {
    read("volume.txt").and_then(|t| t.trim().parse::<f32>().ok()).map_or(1.0, |v| v.clamp(0.0, 1.0))
}

pub fn save_volume(v: f32) { write("volume.txt", v.to_string()); }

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
            id.set_string("", "Аудиофайл MP3")?;
            id.create("DefaultIcon")?.set_string("", &format!("\"{exe}\",0"))?;
            id.create(r"shell\open\command")?.set_string("", &format!("\"{exe}\" \"%1\""))?;
            HKCU.create(r"Software\Classes\.mp3\OpenWithProgids")?.set_string("Nocturne.mp3", "")?;
            let caps = HKCU.create(r"Software\Nocturne\Capabilities")?;
            caps.set_string("ApplicationName", "Nocturne")?;
            caps.set_string("ApplicationDescription", "Лёгкий музыкальный плеер")?;
            caps.create("FileAssociations")?.set_string(".mp3", "Nocturne.mp3")?;
            HKCU.create(r"Software\RegisteredApplications")?.set_string("Nocturne", r"Software\Nocturne\Capabilities")
        };
        if write().is_ok() {
            let _ = std::process::Command::new("explorer.exe").arg("ms-settings:defaultapps?registeredAppUser=Nocturne").spawn();
        }
    }
}
