//! Медиаклавиши и системная панель Windows (SMTC). Окно для этого не нужно.

#[derive(Clone, Copy)]
pub enum Key { Toggle, Next, Prev }

#[cfg(windows)]
mod imp {
    use super::Key;
    use std::cell::RefCell;
    use windows::{core::Result, Foundation::TypedEventHandler, Media::*, Media::Playback::MediaPlayer};

    thread_local! {
        static SMTC: RefCell<Option<(MediaPlayer, SystemMediaTransportControls, String, bool)>> = const { RefCell::new(None) };
    }

    fn create(on_key: fn(Key)) -> Result<(MediaPlayer, SystemMediaTransportControls)> {
        // MediaPlayer ничего не играет: он нужен только ради доступа к SMTC
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        let c = player.SystemMediaTransportControls()?;
        c.SetIsEnabled(true)?;
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.SetIsNextEnabled(true)?;
        c.SetIsPreviousEnabled(true)?;
        c.ButtonPressed(&TypedEventHandler::new(move |_, args: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            if let Some(a) = args.as_ref() {
                match a.Button()? {
                    SystemMediaTransportControlsButton::Play | SystemMediaTransportControlsButton::Pause => on_key(Key::Toggle),
                    SystemMediaTransportControlsButton::Next => on_key(Key::Next),
                    SystemMediaTransportControlsButton::Previous => on_key(Key::Prev),
                    _ => {}
                }
            }
            Ok(())
        }))?;
        Ok((player, c))
    }

    pub fn init(on_key: fn(Key)) {
        if let Ok((p, c)) = create(on_key) {
            SMTC.set(Some((p, c, String::new(), false)));
        }
    }

    pub fn shutdown() {
        std::mem::forget(SMTC.take());
    }

    pub fn publish(title: Option<&str>, playing: bool) {
        SMTC.with_borrow_mut(|s| {
            let (Some((_, c, last, was)), Some(title)) = (s.as_mut(), title) else { return };
            if last == title && *was == playing { return; }
            *last = title.into();
            *was = playing;
            let _ = (|| -> Result<()> {
                c.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
                let d = c.DisplayUpdater()?;
                d.SetType(MediaPlaybackType::Music)?;
                d.MusicProperties()?.SetTitle(&title.into())?;
                d.Update()
            })();
        });
    }
}

#[cfg(windows)]
pub use imp::{init, publish, shutdown};

#[cfg(not(windows))]
pub fn init(_: fn(Key)) {}
#[cfg(not(windows))]
pub fn publish(_: Option<&str>, _: bool) {}
#[cfg(not(windows))]
pub fn shutdown() {}
