//! Platform transport controls. Windows forwards System Media Transport
//! Controls events to the player; other desktops currently expose no system
//! media integration.
use super::*;

#[cfg(not(windows))]
use std::sync::atomic::AtomicI8;

#[cfg(windows)]
use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use std::sync::atomic::{AtomicI8, Ordering};
#[cfg(windows)]
use windows::{
    core::{factory, Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus as Status, MediaPlaybackType,
        PlaybackPositionChangeRequestedEventArgs as Seek, SystemMediaTransportControls as Controls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Press,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

#[cfg(not(windows))]
pub struct Media {
    pub direction: Arc<AtomicI8>,
}

#[cfg(not(windows))]
impl Media {
    pub fn start(_w: &Window, _player: &Player) -> Option<Self> {
        None
    }
    pub fn sync(&mut self, _a: &PlayerState) -> Result<(), ()> {
        Ok(())
    }
}

#[cfg(windows)]
pub struct Media {
    controls: Controls,
    keys: i64,
    seek: Option<i64>,
    last: Option<(String, Status)>,
    at: u64,
    pub direction: Arc<AtomicI8>,
}
#[cfg(windows)]
impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.keys);
        if let Some(token) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        let _ = self.controls.SetIsEnabled(false);
        if let Ok(d) = self.controls.DisplayUpdater() {
            let _ = d.ClearAll();
            let _ = d.Update();
        }
    }
}
#[cfg(windows)]
impl Media {
    pub fn start(w: &Window, player: &Player) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = w.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::attach(HWND(handle.hwnd.get() as _), player).ok()
    }
    fn attach(hwnd: HWND, player: &Player) -> Result<Self> {
        let api = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
        // The winit host owns this HWND for the entire media session.
        let controls: Controls = unsafe { api.GetForWindow(hwnd)? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        let p = player.clone();
        let direction = Arc::new(AtomicI8::new(0));
        let dir = direction.clone();
        let keys = controls.ButtonPressed(&TypedEventHandler::<Controls, Press>::new(
            move |_, args| {
                if let Some(event) = args.as_ref() {
                    if let Some(cmd) = command(event.Button()?, p.snapshot().is_playing()) {
                        match cmd {
                            PlayerCommand::Next => dir.store(1, Ordering::Relaxed),
                            PlayerCommand::Previous => dir.store(-1, Ordering::Relaxed),
                            _ => (),
                        }
                        p.send(cmd)
                    }
                }
                Ok(())
            },
        ))?;
        let p = player.clone();
        let seek = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<Controls, Seek>::new(
                move |_, args| {
                    if let Some(e) = args.as_ref() {
                        p.seek_ms(
                            (e.RequestedPlaybackPosition()?.Duration.max(0) as u64 / 10000)
                                .min(p.snapshot().duration_ms),
                        )
                    }
                    Ok(())
                },
            ))
            .ok();
        Ok(Self {
            controls,
            keys,
            seek,
            last: None,
            at: 0,
            direction,
        })
    }
    pub fn sync(&mut self, a: &PlayerState) -> Result<()> {
        let Some(song) = &a.now_playing else {
            if self.last.take().is_some() {
                self.controls.SetPlaybackStatus(Status::Stopped)?;
                self.controls.SetIsEnabled(false)?
            }
            return Ok(());
        };
        let status = if a.is_playing() {
            Status::Playing
        } else {
            Status::Paused
        };
        let changed = self.last.as_ref().is_none_or(|(u, _)| u != &song.uri);
        if changed {
            let d = self.controls.DisplayUpdater()?;
            d.ClearAll()?;
            d.SetType(MediaPlaybackType::Music)?;
            let m = d.MusicProperties()?;
            m.SetTitle(&HSTRING::from(&song.title))?;
            m.SetArtist(&HSTRING::from(&song.artist_names))?;
            if let Some(album) = &song.album {
                m.SetAlbumTitle(&HSTRING::from(&album.name))?
            }
            d.Update()?;
            self.controls.SetIsEnabled(true)?;
        }
        if changed || self.last.as_ref().is_none_or(|(_, s)| *s != status) {
            self.controls.SetPlaybackStatus(status)?;
            self.last = Some((song.uri.clone(), status))
        } else if self.at.abs_diff(a.position_ms) < 1000 {
            return Ok(());
        }
        self.at = a.position_ms;
        let t = Timeline::new()?;
        let span = |n: u64| TimeSpan {
            Duration: n as i64 * 10000,
        };
        t.SetStartTime(span(0))?;
        t.SetMinSeekTime(span(0))?;
        t.SetEndTime(span(a.duration_ms))?;
        t.SetMaxSeekTime(span(a.duration_ms))?;
        t.SetPosition(span(a.position_ms.min(a.duration_ms)))?;
        self.controls.UpdateTimelineProperties(&t)
    }
}
#[cfg(windows)]
fn command(button: Button, running: bool) -> Option<PlayerCommand> {
    Some(match button {
        Button::Play if !running => PlayerCommand::TogglePause,
        Button::Pause if running => PlayerCommand::TogglePause,
        Button::Next => PlayerCommand::Next,
        Button::Previous => PlayerCommand::Previous,
        Button::Stop => PlayerCommand::Stop,
        _ => return None,
    })
}
#[cfg(windows)]
#[test]
fn transport_commands_are_idempotent() {
    use PlayerCommand::*;
    assert!(command(Button::Play, true).is_none());
    assert!(command(Button::Pause, false).is_none());
    assert!(matches!(command(Button::Pause, true), Some(TogglePause)));
    assert!(matches!(command(Button::Play, false), Some(TogglePause)));
    assert!(matches!(command(Button::Next, true), Some(Next)));
    assert!(matches!(command(Button::Previous, true), Some(Previous)));
    assert!(matches!(command(Button::Stop, true), Some(Stop)));
}
