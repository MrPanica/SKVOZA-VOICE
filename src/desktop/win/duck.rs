//! Temporarily scale active render sessions. Never touch the microphone,
//! endpoint master volume, mute state, or unrelated inactive sessions.
use std::{
    collections::HashMap,
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use windows::{
    Win32::{Media::Audio::*, System::Com::*},
    core::Interface,
};

const RATIO: f32 = 0.20;
const WORKER: &str = "--skvoza-audio-sessions";

// A separate, short-lived helper also sees EOF if the GUI is killed. It owns
// all COM interfaces on its own thread and never receives audio or text.
#[derive(Default)]
pub(super) struct Duck {
    child: Option<Child>,
    requested: bool,
}

impl Duck {
    pub fn sync(&mut self, recording: bool) -> bool {
        if self.requested == recording {
            return true;
        }
        self.requested = recording;
        if recording {
            match spawn_worker() {
                Ok(child) => self.child = Some(child),
                Err(_) => return false,
            }
        } else {
            self.close();
        }
        true
    }
    fn close(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            // Normally restoration finishes within a few milliseconds. Never
            // terminate the helper while it is restoring audio.
            for _ in 0..20 {
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        }
    }
}
impl Drop for Duck {
    fn drop(&mut self) {
        self.close();
    }
}

fn spawn_worker() -> std::io::Result<Child> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(WORKER)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&std::process::id().to_le_bytes())?;
    Ok(child)
}

pub(super) fn worker() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(WORKER)) {
        return false;
    }
    let mut bytes = [0; 4];
    if std::io::stdin().read_exact(&mut bytes).is_err() {
        return true;
    }
    let owner = u32::from_le_bytes(bytes);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0u8; 1]);
        let _ = tx.send(());
    });
    let _com = super::field::Apartment::new();
    let mut sessions = Sessions::default();
    while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        sessions.refresh(|pid| pid != owner && pid != std::process::id());
        if !matches!(
            rx.recv_timeout(Duration::from_millis(650)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    true
}

trait Level {
    fn get(&self) -> Option<f32>;
    fn set(&self, level: f32) -> bool;
}

impl Level for ISimpleAudioVolume {
    fn get(&self) -> Option<f32> {
        unsafe { self.GetMasterVolume().ok() }
    }
    fn set(&self, level: f32) -> bool {
        unsafe { self.SetMasterVolume(level, std::ptr::null()).is_ok() }
    }
}

struct Reduced<T: Level> {
    session: T,
    original: f32,
    applied: f32,
}
impl<T: Level> Reduced<T> {
    fn new(session: T) -> Option<Self> {
        let original = session.get()?;
        if original <= 0. || original > 1. {
            return None;
        }
        let applied = original * RATIO;
        session.set(applied).then(|| Self {
            session,
            original,
            applied,
        })
    }
}
impl<T: Level> Drop for Reduced<T> {
    fn drop(&mut self) {
        // A mixer adjustment made by the user during capture wins.
        if self
            .session
            .get()
            .is_some_and(|v| (v - self.applied).abs() < 0.00001)
        {
            self.session.set(self.original);
        }
    }
}

#[derive(Default)]
struct Sessions(HashMap<String, Reduced<ISimpleAudioVolume>>);
impl Sessions {
    fn refresh(&mut self, include: impl Fn(u32) -> bool) {
        unsafe {
            let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            let Ok(devices) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return;
            };
            for i in 0..devices.GetCount().unwrap_or(0) {
                let Ok(list) = devices
                    .Item(i)
                    .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                    .and_then(|m| m.GetSessionEnumerator())
                else {
                    continue;
                };
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(control) = list
                        .GetSession(j)
                        .and_then(|c| c.cast::<IAudioSessionControl2>())
                    else {
                        continue;
                    };
                    if !control
                        .GetState()
                        .is_ok_and(|s| s == AudioSessionStateActive)
                        || !control.GetProcessId().is_ok_and(&include)
                    {
                        continue;
                    }
                    let Ok(id) = control.GetSessionInstanceIdentifier() else {
                        continue;
                    };
                    let key = id.to_string();
                    CoTaskMemFree(Some(id.as_ptr().cast()));
                    let Ok(key) = key else {
                        continue;
                    };
                    if self.0.contains_key(&key) {
                        continue;
                    }
                    let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                        continue;
                    };
                    if volume.GetMute().is_ok_and(|m| !m.as_bool())
                        && let Some(reduced) = Reduced::new(volume)
                    {
                        self.0.insert(key, reduced);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    impl Level for Rc<Cell<f32>> {
        fn get(&self) -> Option<f32> {
            Some(self.as_ref().get())
        }
        fn set(&self, v: f32) -> bool {
            self.as_ref().set(v);
            true
        }
    }
    #[test]
    fn restores_on_stop_or_cancel_and_respects_user_changes() {
        let level = Rc::new(Cell::new(0.75));
        let guard = Reduced::new(level.clone()).unwrap();
        assert_eq!(level.as_ref().get(), 0.15);
        drop(guard);
        assert_eq!(level.as_ref().get(), 0.75);
        let guard = Reduced::new(level.clone()).unwrap();
        level.as_ref().set(0.42);
        drop(guard);
        assert_eq!(level.as_ref().get(), 0.42);
        level.as_ref().set(0.);
        assert!(Reduced::new(level).is_none());
    }
    #[test]
    #[ignore = "requires a Windows playback device, runs on this test's silent session only"]
    fn silent_session_is_reduced_once_and_restored() {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let _com = super::super::field::Apartment::new();
        let host = cpal::default_host();
        let device = host.default_output_device().unwrap();
        let config = device.default_output_config().unwrap();
        let stream = device
            .build_output_stream(
                config.into(),
                |buf: &mut [f32], _| buf.fill(0.),
                |_| {},
                None,
            )
            .unwrap();
        stream.play().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let mut sessions = Sessions::default();
        for _ in 0..2 {
            sessions.refresh(|pid| pid == std::process::id());
        }
        assert_eq!(sessions.0.len(), 1);
        let s = sessions.0.values().next().unwrap();
        let volume = s.session.clone();
        let original = s.original;
        assert!((volume.get().unwrap() - original * RATIO).abs() < 0.0001);
        drop(sessions);
        assert!((volume.get().unwrap() - original).abs() < 0.0001);
    }
}
