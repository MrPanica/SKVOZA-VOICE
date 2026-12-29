//! A held shortcut owns just the recording it started. Releasing it must
//! never restart a cancelled, failed or automatically completed recording.
use super::*;
use crate::desktop::shortcut::{ALT, CTRL, META, SHIFT};
use std::time::{Duration, Instant};

// Let Ctrl+Alt+letter and other regular shortcuts win over modifier pairs.
const DELAY: Duration = Duration::from_millis(180);

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    Waiting(Instant),
    Recording,
}

impl Gesture {
    pub fn pending(&self) -> bool {
        matches!(self, Self::Waiting(_))
    }
    pub fn tracking(&self) -> bool {
        !matches!(self, Self::Idle)
    }
    pub fn observe_modifiers(&mut self, matched: bool, mode: Mode, now: Instant) {
        if self.pending() && (!matched || mode.active()) {
            *self = Self::Idle;
        } else if !self.tracking() && matched && !mode.active() {
            *self = Self::Waiting(now);
        }
    }
    pub fn start(&mut self, mode: Mode) -> Option<Action> {
        if mode.active() || matches!(self, Self::Recording) {
            return None;
        }
        *self = Self::Recording;
        Some(Action::BeginHold)
    }
    pub fn poll(&mut self, mode: Mode, down: bool, now: Instant) -> Option<Action> {
        match self {
            Self::Waiting(_) if mode.active() => *self = Self::Idle,
            Self::Waiting(t) if now.duration_since(*t) >= DELAY => {
                if down {
                    return self.start(mode);
                }
                *self = Self::Idle;
            }
            Self::Recording if !matches!(mode, Mode::Opening | Mode::Live) => *self = Self::Idle,
            Self::Recording if !down => {
                *self = Self::Idle;
                return Some(Action::Toggle);
            }
            _ => {}
        }
        None
    }
}

pub(super) fn down(key: Chord) -> bool {
    let pressed = |k: u16| unsafe { GetAsyncKeyState(k as i32) < 0 };
    pressed(key.key)
        && (key.mods & CTRL == 0 || pressed(VK_CONTROL))
        && (key.mods & ALT == 0 || pressed(VK_MENU))
        && (key.mods & SHIFT == 0 || pressed(VK_SHIFT))
        && (key.mods & META == 0 || pressed(VK_LWIN) || pressed(VK_RWIN))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_is_once_and_only_owns_our_recording() {
        let t = Instant::now();
        let mut h = Gesture::default();
        assert_eq!(h.start(Mode::Hidden), Some(Action::BeginHold));
        assert_eq!(h.start(Mode::Live), None);
        assert_eq!(h.poll(Mode::Live, true, t), None);
        assert_eq!(h.poll(Mode::Live, false, t), Some(Action::Toggle));
        assert_eq!(h.poll(Mode::Busy, false, t), None);
        assert_eq!(h.poll(Mode::Hidden, false, t), None);
        for m in [Mode::Hidden, Mode::Busy, Mode::Notice] {
            h.start(Mode::Hidden);
            assert_eq!(h.poll(m, false, t), None);
            assert!(!h.tracking());
        }
    }
    #[test]
    fn hold_does_not_stop_a_toggle_recording() {
        let t = Instant::now();
        let mut h = Gesture::default();
        h.observe_modifiers(true, Mode::Hidden, t);
        h.observe_modifiers(false, Mode::Hidden, t); // Ctrl joined the initial Alt.
        assert_eq!(h.poll(Mode::Live, true, t + DELAY), None);
        assert_eq!(h.start(Mode::Live), None);
        h.observe_modifiers(true, Mode::Live, t);
        assert_eq!(h.poll(Mode::Live, false, t + DELAY), None);
        assert!(!h.tracking());
    }
    #[test]
    fn modifier_pair_waits_for_a_deliberate_hold() {
        let t = Instant::now();
        let mut h = Gesture::default();
        h.observe_modifiers(true, Mode::Hidden, t);
        assert_eq!(h.poll(Mode::Hidden, true, t), None);
        h.observe_modifiers(false, Mode::Hidden, t);
        assert_eq!(h.poll(Mode::Hidden, true, t + DELAY), None);
        h.observe_modifiers(true, Mode::Hidden, t);
        assert_eq!(
            h.poll(Mode::Hidden, true, t + DELAY),
            Some(Action::BeginHold)
        );
        assert_eq!(
            h.poll(Mode::Opening, false, t + DELAY),
            Some(Action::Toggle)
        );
    }
}
