//! Shared key names and modifiers. Never persist translated text or a keyboard layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub mods: u8,
    pub key: u16,
}

pub const ALT: u8 = 1;
pub const CTRL: u8 = 2;
pub const SHIFT: u8 = 4;
pub const META: u8 = 8;
pub const DEFAULT: Chord = Chord {
    mods: CTRL | SHIFT,
    key: 32,
};
pub fn preset(n: usize) -> Chord {
    Chord {
        key: [32, 119, 120].get(n).copied().unwrap_or(32),
        ..DEFAULT
    }
}

impl Chord {
    #[cfg(windows)]
    pub fn modifier_pair(self) -> bool {
        // Canonical representation, independent of which key was pressed first.
        matches!((self.mods, self.key), (CTRL | SHIFT, 164) | (CTRL, 16))
    }

    #[cfg(windows)]
    pub fn single_modifier(self) -> bool {
        // Left/right Shift, left/right Ctrl, left Alt. Leave AltGr and Win alone.
        self.mods == 0 && matches!(self.key, 160..=164)
    }
    #[cfg(windows)]
    pub fn uses_raw_input(self) -> bool {
        self.modifier_pair() || self.single_modifier()
    }
    #[cfg(windows)]
    pub fn hold_valid(self) -> bool {
        self.valid() || self.single_modifier()
    }
    pub fn valid(self) -> bool {
        #[cfg(windows)]
        if self.modifier_pair() {
            return true;
        }
        self.mods <= 15
            && !matches!(self.key,0|16..=18|91|92|160..=165|229|231)
            && (self.key <= 254 || (self.key == 256 && !cfg!(windows)))
            && (self.mods != 0 || matches!(self.key,19|44|112..=135|173..=179))
    }
    pub fn label(self) -> String {
        let mut parts = Vec::<String>::new();
        for (flag, name) in [
            (CTRL, "Ctrl"),
            (SHIFT, "Shift"),
            (
                ALT,
                if cfg!(target_os = "macos") {
                    "Option"
                } else {
                    "Alt"
                },
            ),
            (
                META,
                if cfg!(windows) {
                    "Win"
                } else if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Super"
                },
            ),
        ] {
            if self.mods & flag != 0 {
                parts.push(name.into());
            }
        }
        let name = match self.key {
            #[cfg(windows)]
            160 => "Left Shift".into(),
            #[cfg(windows)]
            161 => "Right Shift".into(),
            #[cfg(windows)]
            162 => "Left Ctrl".into(),
            #[cfg(windows)]
            163 => "Right Ctrl".into(),
            #[cfg(windows)]
            164 => "Left Alt".into(),
            #[cfg(windows)]
            16 => "Shift".into(),
            48..=57 | 65..=90 => (self.key as u8 as char).to_string(),
            96..=105 => format!("Num {}", self.key - 96),
            112..=135 => format!("F{}", self.key - 111),
            8 => "Backspace".into(),
            9 => "Tab".into(),
            13 => "Enter".into(),
            19 => "Pause".into(),
            20 => "Caps Lock".into(),
            27 => "Esc".into(),
            32 => "Space".into(),
            33 => "Page Up".into(),
            34 => "Page Down".into(),
            35 => "End".into(),
            36 => "Home".into(),
            37 => "Left".into(),
            38 => "Up".into(),
            39 => "Right".into(),
            40 => "Down".into(),
            44 => "Print Screen".into(),
            45 => "Insert".into(),
            46 => "Delete".into(),
            106 => "Num *".into(),
            107 => "Num +".into(),
            109 => "Num -".into(),
            110 => "Num .".into(),
            111 => "Num /".into(),
            144 => "Num Lock".into(),
            145 => "Scroll Lock".into(),
            173 => "Mute".into(),
            174 => "Volume -".into(),
            175 => "Volume +".into(),
            176 => "Next track".into(),
            177 => "Prev track".into(),
            178 => "Stop".into(),
            179 => "Play".into(),
            186 => ";".into(),
            187 => "=".into(),
            188 => ",".into(),
            189 => "-".into(),
            190 => ".".into(),
            191 => "/".into(),
            192 => "`".into(),
            219 => "[".into(),
            220 => "\\".into(),
            221 => "]".into(),
            222 => "'".into(),
            226 => "Intl \\".into(),
            256 => "Num Enter".into(),
            _ => format!("Key {}", self.key),
        };
        parts.push(name);
        parts.join(" + ")
    }
}
#[cfg(target_os = "linux")]
const X11: &[(u16, u32)] = &[
    (8, 0xff08),
    (9, 0xff09),
    (13, 0xff0d),
    (19, 0xff13),
    (20, 0xffe5),
    (27, 0xff1b),
    (32, 0x20),
    (33, 0xff55),
    (34, 0xff56),
    (35, 0xff57),
    (36, 0xff50),
    (37, 0xff51),
    (38, 0xff52),
    (39, 0xff53),
    (40, 0xff54),
    (44, 0xff61),
    (45, 0xff63),
    (46, 0xffff),
    (48, 0x30),
    (49, 0x31),
    (50, 0x32),
    (51, 0x33),
    (52, 0x34),
    (53, 0x35),
    (54, 0x36),
    (55, 0x37),
    (56, 0x38),
    (57, 0x39),
    (65, 0x61),
    (66, 0x62),
    (67, 0x63),
    (68, 0x64),
    (69, 0x65),
    (70, 0x66),
    (71, 0x67),
    (72, 0x68),
    (73, 0x69),
    (74, 0x6a),
    (75, 0x6b),
    (76, 0x6c),
    (77, 0x6d),
    (78, 0x6e),
    (79, 0x6f),
    (80, 0x70),
    (81, 0x71),
    (82, 0x72),
    (83, 0x73),
    (84, 0x74),
    (85, 0x75),
    (86, 0x76),
    (87, 0x77),
    (88, 0x78),
    (89, 0x79),
    (90, 0x7a),
    (96, 0xffb0),
    (97, 0xffb1),
    (98, 0xffb2),
    (99, 0xffb3),
    (100, 0xffb4),
    (101, 0xffb5),
    (102, 0xffb6),
    (103, 0xffb7),
    (104, 0xffb8),
    (105, 0xffb9),
    (106, 0xffaa),
    (107, 0xffab),
    (109, 0xffad),
    (110, 0xffae),
    (111, 0xffaf),
    (112, 0xffbe),
    (113, 0xffbf),
    (114, 0xffc0),
    (115, 0xffc1),
    (116, 0xffc2),
    (117, 0xffc3),
    (118, 0xffc4),
    (119, 0xffc5),
    (120, 0xffc6),
    (121, 0xffc7),
    (122, 0xffc8),
    (123, 0xffc9),
    (124, 0xffca),
    (125, 0xffcb),
    (126, 0xffcc),
    (127, 0xffcd),
    (128, 0xffce),
    (129, 0xffcf),
    (130, 0xffd0),
    (131, 0xffd1),
    (132, 0xffd2),
    (133, 0xffd3),
    (134, 0xffd4),
    (135, 0xffd5),
    (144, 0xff7f),
    (145, 0xff14),
    (173, 0x1008ff12),
    (174, 0x1008ff11),
    (175, 0x1008ff13),
    (176, 0x1008ff17),
    (177, 0x1008ff16),
    (178, 0x1008ff15),
    (179, 0x1008ff14),
    (186, 0x3b),
    (187, 0x3d),
    (188, 0x2c),
    (189, 0x2d),
    (190, 0x2e),
    (191, 0x2f),
    (192, 0x60),
    (219, 0x5b),
    (220, 0x5c),
    (221, 0x5d),
    (222, 0x27),
    (226, 0x3c),
    (256, 0xff8d),
];
#[cfg(target_os = "linux")]
impl Chord {
    pub fn x11(self) -> Option<u32> {
        X11.iter().find(|e| e.0 == self.key).map(|e| e.1)
    }
    pub fn from_x11(symbols: &[u32], mask: u16) -> Option<Self> {
        let mods = (if mask & 4 != 0 { CTRL } else { 0 })
            | (if mask & 1 != 0 { SHIFT } else { 0 })
            | (if mask & 8 != 0 { ALT } else { 0 })
            | (if mask & 64 != 0 { META } else { 0 });
        let key = symbols
            .iter()
            .find_map(|s| X11.iter().find(|e| e.1 == *s).map(|e| e.0))?;
        Some(Self { mods, key })
    }
}
#[cfg(target_os = "macos")]
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
#[cfg(target_os = "macos")]
const APPLE: &[(u16, u16, Code)] = &[
    (8, 51, Code::Backspace),
    (9, 48, Code::Tab),
    (13, 36, Code::Enter),
    (20, 57, Code::CapsLock),
    (27, 53, Code::Escape),
    (32, 49, Code::Space),
    (33, 116, Code::PageUp),
    (34, 121, Code::PageDown),
    (35, 119, Code::End),
    (36, 115, Code::Home),
    (37, 123, Code::ArrowLeft),
    (38, 126, Code::ArrowUp),
    (39, 124, Code::ArrowRight),
    (40, 125, Code::ArrowDown),
    (45, 114, Code::Insert),
    (46, 117, Code::Delete),
    (48, 29, Code::Digit0),
    (49, 18, Code::Digit1),
    (50, 19, Code::Digit2),
    (51, 20, Code::Digit3),
    (52, 21, Code::Digit4),
    (53, 23, Code::Digit5),
    (54, 22, Code::Digit6),
    (55, 26, Code::Digit7),
    (56, 28, Code::Digit8),
    (57, 25, Code::Digit9),
    (65, 0, Code::KeyA),
    (66, 11, Code::KeyB),
    (67, 8, Code::KeyC),
    (68, 2, Code::KeyD),
    (69, 14, Code::KeyE),
    (70, 3, Code::KeyF),
    (71, 5, Code::KeyG),
    (72, 4, Code::KeyH),
    (73, 34, Code::KeyI),
    (74, 38, Code::KeyJ),
    (75, 40, Code::KeyK),
    (76, 37, Code::KeyL),
    (77, 46, Code::KeyM),
    (78, 45, Code::KeyN),
    (79, 31, Code::KeyO),
    (80, 35, Code::KeyP),
    (81, 12, Code::KeyQ),
    (82, 15, Code::KeyR),
    (83, 1, Code::KeyS),
    (84, 17, Code::KeyT),
    (85, 32, Code::KeyU),
    (86, 9, Code::KeyV),
    (87, 13, Code::KeyW),
    (88, 7, Code::KeyX),
    (89, 16, Code::KeyY),
    (90, 6, Code::KeyZ),
    (96, 82, Code::Numpad0),
    (97, 83, Code::Numpad1),
    (98, 84, Code::Numpad2),
    (99, 85, Code::Numpad3),
    (100, 86, Code::Numpad4),
    (101, 87, Code::Numpad5),
    (102, 88, Code::Numpad6),
    (103, 89, Code::Numpad7),
    (104, 91, Code::Numpad8),
    (105, 92, Code::Numpad9),
    (106, 67, Code::NumpadMultiply),
    (107, 69, Code::NumpadAdd),
    (109, 78, Code::NumpadSubtract),
    (110, 65, Code::NumpadDecimal),
    (111, 75, Code::NumpadDivide),
    (112, 122, Code::F1),
    (113, 120, Code::F2),
    (114, 99, Code::F3),
    (115, 118, Code::F4),
    (116, 96, Code::F5),
    (117, 97, Code::F6),
    (118, 98, Code::F7),
    (119, 100, Code::F8),
    (120, 101, Code::F9),
    (121, 109, Code::F10),
    (122, 103, Code::F11),
    (123, 111, Code::F12),
    (124, 105, Code::F13),
    (125, 107, Code::F14),
    (126, 113, Code::F15),
    (127, 106, Code::F16),
    (128, 64, Code::F17),
    (129, 79, Code::F18),
    (130, 80, Code::F19),
    (131, 90, Code::F20),
    (144, 71, Code::NumLock),
    (173, 74, Code::AudioVolumeMute),
    (174, 73, Code::AudioVolumeDown),
    (175, 72, Code::AudioVolumeUp),
    (186, 41, Code::Semicolon),
    (187, 24, Code::Equal),
    (188, 43, Code::Comma),
    (189, 27, Code::Minus),
    (190, 47, Code::Period),
    (191, 44, Code::Slash),
    (192, 50, Code::Backquote),
    (219, 33, Code::BracketLeft),
    (220, 42, Code::Backslash),
    (221, 30, Code::BracketRight),
    (222, 39, Code::Quote),
    (226, 10, Code::IntlBackslash),
    (256, 76, Code::NumpadEnter),
];
#[cfg(target_os = "macos")]
impl Chord {
    pub fn from_mac(scan: u16, mods: u8) -> Option<Self> {
        let key = APPLE.iter().find(|e| e.1 == scan)?.0;
        Some(Self { mods, key })
    }
    pub fn mac(self) -> Option<HotKey> {
        let code = APPLE.iter().find(|e| e.0 == self.key)?.2;
        let mut flags = Modifiers::empty();
        for (bit, flag) in [
            (CTRL, Modifiers::CONTROL),
            (SHIFT, Modifiers::SHIFT),
            (ALT, Modifiers::ALT),
            (META, Modifiers::META),
        ] {
            if self.mods & bit != 0 {
                flags |= flag;
            }
        }
        Some(HotKey::new(Some(flags), code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        assert_eq!(DEFAULT.label(), "Ctrl + Shift + Space");
        assert_eq!(preset(1).label(), "Ctrl + Shift + F8");
        assert!(Chord { mods: 0, key: 117 }.valid());
        assert!(!Chord { mods: 0, key: 81 }.valid());
        assert!(
            Chord {
                mods: ALT | CTRL,
                key: 81
            }
            .valid()
        );
        assert!(
            !Chord {
                mods: CTRL,
                key: 17
            }
            .valid()
        );
    }
}
