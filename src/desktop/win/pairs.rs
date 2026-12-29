//! Modifier shortcuts pass through to the foreground app. Match on release so
//! ordinary shortcuts such as Ctrl+Alt+K cannot start a dictation.
use super::*;
use crate::desktop::shortcut::{CTRL, SHIFT};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};

pub(super) fn listen(hwnd: HWND) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1, // Generic desktop
        usUsage: 6,     // Keyboard
        dwFlags: if hwnd.is_null() {
            RIDEV_REMOVE
        } else {
            RIDEV_INPUTSINK
        },
        hwndTarget: hwnd,
    };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

const LCTRL: u8 = 1;
const RCTRL: u8 = 2;
const LSHIFT: u8 = 4;
const RSHIFT: u8 = 8;
const LALT: u8 = 16;
const RALT: u8 = 32;
const LWIN: u8 = 64;
const RWIN: u8 = 128;

fn modifier(key: u16, scan: u16, extended: bool) -> u8 {
    match key {
        VK_CONTROL if extended => RCTRL,
        VK_LCONTROL | VK_CONTROL => LCTRL,
        VK_RCONTROL => RCTRL,
        VK_SHIFT if scan == 0x36 => RSHIFT,
        VK_LSHIFT | VK_SHIFT => LSHIFT,
        VK_RSHIFT => RSHIFT,
        VK_MENU if extended => RALT,
        VK_LMENU | VK_MENU => LALT,
        VK_RMENU => RALT,
        VK_LWIN => LWIN,
        VK_RWIN => RWIN,
        _ => 0,
    }
}

// Store modifier bits only. Other key events invalidate the current gesture.
#[derive(Default)]
pub(super) struct Press {
    held: u8,
    seen: u8,
    cancelled: bool,
}

impl Press {
    pub(super) fn raw(&mut self, handle: LPARAM) -> Option<Chord> {
        let mut input = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let bytes = unsafe {
            GetRawInputData(
                handle as _,
                RID_INPUT,
                (&raw mut input).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if bytes == u32::MAX
            || bytes < (size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>()) as u32
            || input.header.dwType != RIM_TYPEKEYBOARD
        {
            *self = Self::default();
            return None;
        }
        // The header identifies the keyboard member of the raw input union.
        let key = unsafe { input.data.keyboard };
        self.update(
            key.VKey,
            key.MakeCode,
            key.Flags as u32 & RI_KEY_E0 != 0,
            key.Flags as u32 & RI_KEY_BREAK != 0,
        )
    }

    pub(super) fn update(
        &mut self,
        key: u16,
        scan: u16,
        extended: bool,
        up: bool,
    ) -> Option<Chord> {
        let bit = modifier(key, scan, extended);
        if bit == 0 {
            self.cancel();
            return None;
        }
        if !up {
            if self.held & bit == 0 {
                // A second press before all modifiers are released is ambiguous.
                self.cancelled |= self.seen & bit != 0;
                self.seen |= bit;
                self.held |= bit;
            }
            return None;
        }
        if self.held & bit == 0 {
            return None;
        }
        self.held &= !bit;
        if self.held != 0 {
            return None;
        }
        std::mem::take(self).candidate()
    }

    pub(super) fn cancel(&mut self) {
        self.cancelled |= self.held != 0;
    }

    pub(super) fn down(&self) -> Option<Chord> {
        (self.held == self.seen).then(|| self.candidate()).flatten()
    }

    fn candidate(&self) -> Option<Chord> {
        let bits = self.seen;
        if self.cancelled || bits & (RALT | LWIN | RWIN) != 0 {
            return None;
        }
        if bits.count_ones() == 1 {
            let key = match bits {
                LALT => VK_LMENU,
                LCTRL => VK_LCONTROL,
                RCTRL => VK_RCONTROL,
                LSHIFT => VK_LSHIFT,
                RSHIFT => VK_RSHIFT,
                _ => return None,
            };
            return Some(Chord { mods: 0, key });
        }
        if bits.count_ones() != 2 {
            return None;
        }
        let ctrl = bits & (LCTRL | RCTRL) != 0;
        let shift = bits & (LSHIFT | RSHIFT) != 0;
        if bits & LALT != 0 {
            Some(Chord {
                mods: if ctrl { CTRL } else { SHIFT },
                key: VK_LMENU,
            })
        } else if ctrl && shift {
            Some(Chord {
                mods: CTRL,
                key: VK_SHIFT,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WANTED: Chord = Chord {
        mods: CTRL,
        key: VK_LMENU,
    };

    #[test]
    fn both_orders_once_on_last_release() {
        for ctrl in [VK_LCONTROL, VK_RCONTROL] {
            for (a, b) in [(ctrl, VK_LMENU), (VK_LMENU, ctrl)] {
                for (first, last) in [(a, b), (b, a)] {
                    let mut press = Press::default();
                    for k in [a, b, b] {
                        assert_eq!(press.update(k, 0, false, false), None);
                    }
                    assert_eq!(press.update(first, 0, false, true), None);
                    assert_eq!(press.update(last, 0, false, true), Some(WANTED));
                    assert_eq!(press.update(last, 0, false, true), None);
                }
            }
        }
    }

    #[test]
    fn right_alt_and_longer_shortcuts_never_match() {
        let mut p = Press::default();
        for other in [VK_SHIFT, VK_SPACE, VK_DELETE, VK_LWIN, VK_RMENU, 0x51] {
            for (k, up) in [
                (VK_CONTROL, false),
                (VK_MENU, false),
                (other, false),
                (other, true),
                (VK_MENU, true),
                (VK_CONTROL, true),
            ] {
                assert_eq!(p.update(k, 0, false, up), None);
            }
        }
        for extended in [true, false] {
            assert_eq!(p.update(VK_CONTROL, 0x1d, false, false), None);
            assert_eq!(p.update(VK_MENU, 0x38, extended, false), None);
            assert_eq!(p.update(VK_MENU, 0x38, extended, true), None);
            assert_eq!(
                p.update(VK_CONTROL, 0x1d, false, true),
                (!extended).then_some(WANTED)
            );
        }
    }

    #[test]
    fn only_a_clean_single_modifier_can_start_a_hold() {
        for key in [VK_LMENU, VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT] {
            let single = Chord { mods: 0, key };
            assert!(single.hold_valid() && !single.valid());
            let mut press = Press::default();
            press.update(key, 0, false, false);
            assert_eq!(press.down(), Some(single));
            assert_eq!(press.update(key, 0, false, true), Some(single));
        }
        let mut press = Press::default();
        for other in [VK_TAB, VK_LCONTROL] {
            press.update(VK_LMENU, 0, false, false);
            if other == VK_LCONTROL {
                press.cancel(); // Already began a hold.
            }
            press.update(other, 0, false, false);
            assert_eq!(press.down(), None);
            press.update(other, 0, false, true);
            assert_eq!(press.down(), None);
            assert_eq!(press.update(VK_LMENU, 0, false, true), None);
        }
    }

    #[test]
    fn pair_settings_roundtrip() {
        use crate::desktop::custom_key;
        for (a, b, label) in [
            (VK_CONTROL, VK_LMENU, "Ctrl + Left Alt"),
            (VK_SHIFT, VK_LMENU, "Shift + Left Alt"),
            (VK_RSHIFT, VK_CONTROL, "Ctrl + Shift"),
        ] {
            let mut p = Press::default();
            p.update(a, 0, false, false);
            p.update(b, 0, false, false);
            p.update(a, 0, false, true);
            let k = p.update(b, 0, false, true).unwrap();
            assert!(k.valid() && k.modifier_pair());
            assert_eq!(k.label(), label);
            assert_eq!(
                custom_key(&format!("0 0 1\nchord {} {}\n", k.mods, k.key)),
                Some(k)
            );
        }
        assert_eq!(custom_key("0 0 1\nchord 2 165"), None);
    }
}
