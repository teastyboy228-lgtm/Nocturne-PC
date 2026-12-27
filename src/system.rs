//! Настройки и связь с Windows.
use std::path::PathBuf;

fn volume_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Nocturne").join("volume.txt"))
}

pub fn load_volume() -> f32 {
    volume_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| t.trim().parse::<f32>().ok()).map_or(1.0, |v| v.clamp(0.0, 1.0))
}

pub fn save_volume(v: f32) {
    if let Some(p) = volume_file() {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, v.to_string());
    }
}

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
