//! Shared controls for the focusable preferences window. Dictation has its own
//! small, permanently non-activating surface in ui.rs.
use super::{
    Action, App, Chord, Mode,
    audio::Source,
    menu::LANGS,
    ui::{Canvas, paint},
};
use ab_glyph::{Font, FontRef, ScaleFont, VariableFont, point};
use std::sync::LazyLock;
use tiny_skia::{LineCap, PathBuilder, Pixmap, Stroke, Transform};

pub(super) mod archive;
pub const WIDTH: u32 = 476;
const PROMPT_HEIGHT: u32 = 56;
const RECORDING_HEIGHT: u32 = if cfg!(windows) { 112 } else { 0 };
pub(super) const BASE: u32 = 594 + PROMPT_HEIGHT + RECORDING_HEIGHT;
const INK: u32 = 0xf3f4f5;
pub(super) const PAPER: u32 = 0x17191c;
pub(super) const MINT: u32 = 0x89e6c1;
const SECONDARY: u32 = 0xb1b5bc;
const SOFT: u32 = 0x24272b;
const EDGE: u32 = 0x35383d;
const WARNING: u32 = 0xffc28c;
const FOCUS: u32 = 0xc3d2ff;
type Area = [f32; 4];
const PALETTE: [u32; 7] = [
    MINT, 0x71d6ff, 0x91aaff, 0xc3a3ff, 0xff94be, 0xffaa79, 0xffda73,
];
const INPUT: Area = [28., 114., 420., 42.];
const HOTKEY: Area = [194., 260., 254., 42.];
const HOLD_ROW: f32 = if cfg!(windows) { 56. } else { 0. };
#[cfg(windows)]
const HOLD_KEY: Area = [194., 260. + HOLD_ROW, 254., 42.];
const VISIBLE: usize = 5;
// Without a floating strip (e.g. native Wayland) there is no prompt to configure.
fn base_height(a: &App) -> u32 {
    if a.has_strip {
        BASE
    } else {
        BASE - PROMPT_HEIGHT
    }
}
fn palette_y(a: &App) -> f32 {
    base_height(a) as f32 - 94.
}
fn chip(i: usize, y: f32) -> Area {
    [24. + i as f32 * 40., y - 20., 36., 40.]
}
fn hex_field(y: f32) -> Area {
    [320., y - 20., 128., 40.]
}
fn copy_link(y: f32) -> Area {
    [23., y + 26., 310., 38.]
}
pub(super) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let first = ((a >> shift) & 255) as f32;
        (first + (((b >> shift) & 255) as f32 - first) * t).round() as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
fn luminance(rgb: u32) -> f32 {
    let l = |shift: u32| {
        let v = ((rgb >> shift) & 255) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * l(16) + 0.7152 * l(8) + 0.0722 * l(0)
}
impl App {
    // Preserve the supplied color in the swatch. Lift low-contrast foregrounds only.
    pub(super) fn tint(&self) -> u32 {
        let mut color = self.accent;
        while luminance(color) < 0.36 {
            color = mix(color, 0xffffff, 0.08);
        }
        color
    }
}
#[derive(Default, PartialEq, Eq)]
enum Edit {
    #[default]
    Idle,
    Capture(Action),
    Hex(String),
    Mics(usize),
    Limit(String),
}

#[derive(Default)]
pub struct Panel {
    pub(super) archive: archive::View,
    pub open: bool,
    pub raise: bool,
    over: Option<Action>,
    pressed: Option<Action>,
    focus: Option<Action>,
    edit: Edit,
}
impl Panel {
    pub fn capturing(&self) -> bool {
        matches!(self.edit, Edit::Capture(_))
    }
    #[cfg(target_os = "macos")]
    pub fn editing(&self) -> bool {
        matches!(self.edit, Edit::Capture(_) | Edit::Hex(_) | Edit::Limit(_))
    }
    pub fn stop_capture(&mut self) {
        self.edit = Edit::Idle;
    }
    pub fn sources_changed(&mut self, list: &[Source], id: &str) {
        if let Edit::Mics(current) = &mut self.edit {
            *current = list.iter().position(|v| v.id == id).unwrap_or_default();
            self.pressed = None;
            self.over = None;
        }
    }
    pub fn open_mics(&mut self, list: &[Source], id: &str) -> bool {
        if matches!(self.edit, Edit::Mics(_)) {
            self.edit = Edit::Idle;
            return false;
        }
        self.edit = Edit::Mics(0);
        self.sources_changed(list, id);
        true
    }
    pub fn show(&mut self) {
        self.open = true;
        self.raise = true;
        self.pressed = None;
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    #[cfg(windows)]
    pub fn pointer(&self) -> bool {
        self.over.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Move,
    Down,
    Up,
    Leave,
    CancelPress,
    Escape,
    Next,
    Previous,
    Activate,
    Left,
    Right,
    Keys(Chord),
    WheelUp,
    WheelDown,
}
fn extra(a: &App) -> u32 {
    if !a.status.is_empty() || !a.last_text.is_empty() || (!a.bound && !a.wayland) {
        44
    } else {
        0
    }
}
pub fn height(a: &App) -> u32 {
    if a.prefs.archive.open {
        return archive::HEIGHT;
    }
    base_height(a)
        + extra(a)
        + if a.pinned.is_some() && a.has_strip {
            48
        } else {
            0
        }
}
fn language(i: usize) -> Area {
    [32. + 138. * i as f32, 203., 136., 38.]
}
fn controls(a: &App) -> Vec<(Action, Area)> {
    use Action::*;
    if a.prefs.archive.open {
        return archive::controls(a);
    }
    let mut list = vec![(Microphones, INPUT)];
    if let Edit::Mics(selected) = a.prefs.edit {
        let first = selected / VISIBLE * VISIBLE;
        for i in first..(first + VISIBLE).min(a.sources.len()) {
            list.push((
                SelectMic(i),
                [32., 166. + (i - first) as f32 * 42., 412., 42.],
            ));
        }
        let y = 166. + (a.sources.len() - first).min(VISIBLE) as f32 * 42.;
        if first > 0 {
            list.push((PrevPage, [350., y, 44., 34.]));
        }
        if first + VISIBLE < a.sources.len() {
            list.push((NextPage, [397., y, 44., 34.]));
        }
        list.push((Dismiss, [428., 8., 40., 38.]));
        return list;
    }
    for i in 0..3 {
        list.push((Language(i), language(i)));
    }
    if !a.wayland || a.portal_label.is_some() {
        list.push((Capture, HOTKEY));
    }
    #[cfg(windows)]
    list.push((CaptureHold, HOLD_KEY));
    if !a.wayland {
        list.push((Live(!a.live), [26., 323. + HOLD_ROW, 424., 57.]));
    }
    if a.has_strip {
        list.push((
            CopyPrompt(!a.copy_prompt),
            [26., 381. + HOLD_ROW, 424., 56.],
        ));
    }
    #[cfg(windows)]
    list.push((Duck(!a.duck), [26., 493., 424., 56.]));
    let y = palette_y(a);
    list.push((Login(!a.login), [26., y - 117., 424., 46.]));
    for (i, &color) in PALETTE.iter().enumerate() {
        list.push((Accent(color), chip(i, y)));
    }
    list.push((CustomColor, hex_field(y)));
    if !a.last_text.is_empty() && a.status.is_empty() && (a.bound || a.wayland) {
        list.push((Copy, copy_link(y)));
    }
    if a.pinned.is_some() && a.has_strip {
        list.push((ResetPosition, [323., y + 33. + extra(a) as f32, 126., 37.]));
    }
    let y = height(a) as f32 - 50.;
    list.extend([
        (History, [20., y, 260., 40.]),
        (Quit, [359., y + 1., 99., 38.]),
        (Dismiss, [428., 8., 40., 38.]),
    ]);
    list
}
fn inside([l, t, w, h]: Area, x: f32, y: f32) -> bool {
    x >= l && x < l + w && y >= t && y < t + h
}
pub fn draggable(x: f32, y: f32) -> bool {
    (0.0..70.).contains(&y) && !inside([428., 8., 40., 38.], x, y)
}
fn same(a: Action, b: Action) -> bool {
    #[cfg(windows)]
    if matches!((a, b), (Action::Duck(_), Action::Duck(_))) {
        return true;
    }
    a == b
        || matches!(
            (a, b),
            (Action::Live(_), Action::Live(_))
                | (Action::CopyPrompt(_), Action::CopyPrompt(_))
                | (Action::Login(_), Action::Login(_))
        )
}
fn activate(a: &mut App, act: Action) -> Option<Action> {
    use Action::*;
    a.dirty = true;
    if matches!(act, Archive(_)) {
        return Some(act);
    }
    match act {
        #[cfg(target_os = "linux")]
        Capture if a.wayland => {
            a.prefs.edit = Edit::Idle;
            a.status.clear();
            a.configure_portal = true;
        }
        Capture => capture(a, act),
        #[cfg(windows)]
        CaptureHold => capture(a, act),
        CustomColor => {
            a.prefs.edit = if matches!(a.prefs.edit, Edit::Hex(_)) {
                Edit::Idle
            } else {
                Edit::Hex(String::new())
            };
            a.status.clear();
        }
        PrevPage | NextPage => {
            if let Edit::Mics(i) = &mut a.prefs.edit {
                *i = if act == NextPage {
                    (*i / VISIBLE + 1) * VISIBLE
                } else {
                    (*i / VISIBLE).saturating_sub(1) * VISIBLE
                };
                *i = (*i).min(a.sources.len().saturating_sub(1));
            }
        }
        Microphones => return Some(act),
        _ => {
            if matches!(act, SelectMic(_)) {
                a.prefs.focus = Some(Microphones);
                a.prefs.over = None;
            }
            a.prefs.edit = Edit::Idle;
            return Some(act);
        }
    }
    None
}

fn capture(a: &mut App, act: Action) {
    a.prefs.edit = if a.prefs.edit == Edit::Capture(act) {
        Edit::Idle
    } else {
        Edit::Capture(act)
    };
    a.status.clear();
}
fn raw_key(a: &mut App, key: Chord) -> Option<Action> {
    use Input::*;
    a.dirty = true;
    if key.key == 27 && key.mods == 0 {
        return input(a, Escape, 0., 0.);
    }
    if a.prefs.archive.open
        && !a.prefs.archive.confirming()
        && matches!(a.prefs.edit, Edit::Limit(_))
    {
        return archive::type_limit(a, key);
    }
    #[cfg(windows)]
    if a.prefs.edit == Edit::Capture(Action::CaptureHold) {
        if key.key == 8 && key.mods == 0 {
            return Some(Action::HoldKey(None));
        }
        if !key.hold_valid() {
            a.status = "Нажмите левый Alt, Ctrl, Shift, F-клавишу или сочетание".into();
            return None;
        }
        return Some(Action::HoldKey(Some(key)));
    }
    if a.prefs.capturing() {
        #[cfg(windows)]
        if key.single_modifier() {
            return None;
        }
        if key.key == 8 && key.mods == 0 {
            return Some(Action::Key(super::shortcut::DEFAULT));
        }
        if !key.valid() {
            a.status = "Нажмите сочетание с модификатором или F-клавишу".into();
            return None;
        }
        return Some(Action::Key(key));
    }
    if let Edit::Hex(buf) = &mut a.prefs.edit {
        if key.key == 86 && key.mods & 10 != 0 {
            if let Ok(pasted) = arboard::Clipboard::new().and_then(|mut b| b.get_text()) {
                let code = pasted.trim().trim_start_matches('#');
                if code.len() == 6 && code.chars().all(|v| v.is_ascii_hexdigit()) {
                    *buf = code.to_ascii_uppercase();
                }
            }
        } else if key.key == 8 {
            buf.pop();
        } else if key.key == 65 && key.mods & 10 != 0 {
            buf.clear();
        } else if key.mods == 0 || key.mods == 4 {
            let v = if (96..=105).contains(&key.key) {
                key.key - 48
            } else {
                key.key
            };
            if matches!(v,48..=57|65..=70) {
                buf.push(v as u8 as char);
            }
        }
        if buf.len() == 6
            && let Ok(value) = u32::from_str_radix(buf, 16)
        {
            a.prefs.edit = Edit::Idle;
            return Some(Action::Accent(value));
        }
        if key.key == 13 {
            a.prefs.edit = Edit::Idle;
            return None;
        }
        if key.key != 9 {
            return None;
        }
    }
    let event = match key.key {
        9 if key.mods & 4 != 0 => Previous,
        9 => Next,
        37 | 38 => Left,
        39 | 40 => Right,
        13 | 32 | 256 => Activate,
        87 if cfg!(target_os = "macos") && key.mods == 8 => Escape,
        _ => return None,
    };
    input(a, event, 0., 0.)
}

pub fn input(a: &mut App, event: Input, x: f32, y: f32) -> Option<Action> {
    use Input::*;
    if !a.prefs.open {
        return None;
    }
    if let Keys(k) = event {
        return raw_key(a, k);
    }
    if a.prefs.archive.open {
        if event == Escape {
            return Some(Action::Archive(archive::Command::Back));
        }
        if matches!(event, WheelUp | WheelDown) {
            return Some(Action::Archive(archive::Command::Page(event == WheelDown)));
        }
    }
    if event == Escape {
        if a.prefs.edit == Edit::Idle {
            return Some(Action::Dismiss);
        }
        a.prefs.edit = Edit::Idle;
        a.prefs.over = None;
        a.status.clear();
        a.dirty = true;
        return None;
    }
    if let Edit::Mics(i) = &mut a.prefs.edit {
        let n = a.sources.len();
        if matches!(event, Left | Right | Previous | Next | WheelUp | WheelDown) && n > 0 {
            *i = if matches!(event, Previous | Left | WheelUp) {
                (*i + n - 1) % n
            } else {
                (*i + 1) % n
            };
            a.prefs.over = None;
            a.dirty = true;
            return None;
        }
        if event == Activate && *i < n {
            let item = Action::SelectMic(*i);
            return activate(a, item);
        }
    }
    let choices = controls(a);
    let at = |act| choices.iter().position(|(t, _)| same(*t, act));
    let p = &mut a.prefs;
    let hit = choices
        .iter()
        .find(|(_, r)| inside(*r, x, y))
        .map(|(act, _)| *act);
    let focused = p.focus.and_then(at);
    match event {
        Move | Leave => {
            let over = if event == Leave { None } else { hit };
            if p.over == over {
                return None;
            }
            p.over = over;
        }
        Down => {
            if hit.is_none() {
                p.edit = Edit::Idle;
            }
            p.pressed = hit;
            p.focus = None;
            p.over = hit;
        }
        Up => {
            a.dirty = true;
            p.over = hit;
            if p.pressed.take() == hit
                && let Some(act) = hit
            {
                return activate(a, act);
            }
        }
        CancelPress => {
            p.pressed = None;
            p.over = None;
            p.edit = Edit::Idle;
        }
        Activate => {
            let act = choices[focused?].0;
            return activate(a, act);
        }
        Next | Previous | Left | Right => {
            p.edit = Edit::Idle;
            let dir = if matches!(event, Previous | Left) {
                -1isize
            } else {
                1
            };
            let cycle = |idx: usize, n: usize| (idx as isize + dir).rem_euclid(n as isize) as usize;
            if matches!(event, Left | Right) {
                let target = match focused.map(|i| choices[i].0) {
                    Some(Action::Language(i)) => Some(Action::Language(cycle(i, 3))),
                    Some(Action::Accent(v)) => PALETTE
                        .iter()
                        .position(|&c| c == v)
                        .map(|i| Action::Accent(PALETTE[cycle(i, PALETTE.len())])),
                    _ => None,
                };
                if target.is_some() {
                    p.focus = target;
                    p.over = None;
                    a.dirty = true;
                    return target;
                }
            }
            let mut k = focused
                .map(|i| cycle(i, choices.len()))
                .unwrap_or(if dir > 0 { 0 } else { choices.len() - 1 });
            let active = if PALETTE.contains(&a.accent) {
                a.accent
            } else {
                MINT
            };
            while matches!(choices[k].0,Action::Accent(c) if c!=active)
                || matches!(choices[k].0,Action::Language(i) if i!=a.lang)
            {
                k = cycle(k, choices.len());
            }
            p.focus = Some(choices[k].0);
            p.over = None;
        }
        _ => return None,
    }
    a.dirty = true;
    None
}

pub(super) struct Art {
    pub(super) cv: Canvas,
    fonts: &'static [FontRef<'static>; 4],
}
impl Art {
    pub(super) fn new(w: u32, h: u32, scale: f32) -> Self {
        static FONTS: LazyLock<[FontRef<'static>; 4]> = LazyLock::new(|| {
            std::array::from_fn(|i| {
                let bytes: &'static [u8] = if i == 3 {
                    include_bytes!("../../assets/JetBrainsMono.ttf")
                } else {
                    include_bytes!("../../assets/Onest.ttf")
                };
                let mut f = FontRef::try_from_slice(bytes).unwrap();
                f.set_variation(b"wght", [440., 565., 685., 560.][i]);
                f
            })
        });
        Self {
            cv: Canvas::new(w, h, scale),
            fonts: &FONTS,
        }
    }
    fn advances<'a>(
        &'a self,
        t: &'a str,
        sz: f32,
        weight: usize,
    ) -> impl Iterator<Item = (usize, f32)> + 'a {
        let f = self.fonts[weight].as_scaled(sz * if weight == 3 { 1.32 } else { 1.25 });
        let mut width = 0.;
        let mut prior = None;
        t.char_indices().map(move |(offset, ch)| {
            let id = f.glyph_id(ch);
            width += f.h_advance(id) + prior.map_or(0., |p| f.kern(p, id));
            prior = Some(id);
            (offset + ch.len_utf8(), width)
        })
    }
    pub(super) fn text_width(&self, t: &str, sz: f32, weight: usize) -> f32 {
        self.advances(t, sz, weight)
            .last()
            .map_or(0., |(_, width)| width)
    }
    pub(super) fn text(&mut self, t: &str, x: f32, y: f32, sz: f32, weight: usize, c: u32) {
        let s = self.cv.s;
        let f = self.fonts[weight].as_scaled(sz * if weight == 3 { 1.32 } else { 1.25 } * s);
        let mut x = (x * s).round();
        let base = (y * s + (f.ascent() + f.descent()) * 0.5).round();
        let width = self.cv.pix.width() as usize;
        let height = self.cv.pix.height() as usize;
        let data = self.cv.pix.data_mut();
        let mut prior = None;
        let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        for ch in t.chars() {
            let mut g = f.scaled_glyph(ch);
            x += prior.map_or(0., |p| f.kern(p, g.id));
            g.position = point(x, base);
            x += f.h_advance(g.id);
            prior = Some(g.id);
            let Some(path) = f.outline_glyph(g) else {
                continue;
            };
            let origin = path.px_bounds().min;
            path.draw(|gx, gy, v| {
                let col = (origin.x as i32 + gx as i32) as usize;
                let row = (origin.y as i32 + gy as i32) as usize;
                if col >= width || row >= height {
                    return;
                }
                let i = (row * width + col) * 4;
                for k in 0..3 {
                    let a = data[i + k] as f32;
                    data[i + k] = (a + (rgb[k] as f32 - a) * v.clamp(0., 1.)).round() as u8;
                }
            });
        }
    }
    pub(super) fn center(&mut self, t: &str, b: Area, sz: f32, w: usize, c: u32) {
        self.text(
            t,
            b[0] + (b[2] - self.text_width(t, sz, w)) * 0.5,
            b[1] + b[3] * 0.5,
            sz,
            w,
            c,
        );
    }
    pub(super) fn stroke(&mut self, p: PathBuilder, w: f32, c: u32) {
        self.cv.pix.stroke_path(
            &p.finish().unwrap(),
            &paint(c),
            &Stroke {
                width: w,
                line_cap: LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..Default::default()
            },
            Transform::from_scale(self.cv.s, self.cv.s),
            None,
        );
    }
    fn glow(&mut self, r: Area, rad: f32, on: bool, c: u32) {
        if on {
            self.cv
                .rect([r[0] - 2., r[1] - 2., r[2] + 4., r[3] + 4.], rad + 2., c);
            self.cv.rect(r, rad, PAPER);
        }
    }
    fn fit(&self, t: &str, sz: f32, font: usize, w: f32) -> String {
        let available = w - self.text_width("…", sz, font);
        let mut end = 0;
        for (next, width) in self.advances(t, sz, font).take(180) {
            if width > w {
                return format!("{}…", &t[..end]);
            }
            if width <= available {
                end = next;
            }
            if next == t.len() {
                return t.to_owned();
            }
        }
        if t.is_empty() {
            String::new()
        } else {
            format!("{}…", &t[..end])
        }
    }
    fn header(&mut self, a: &App) {
        self.text(
            if a.prefs.archive.open {
                "История диктовок"
            } else {
                "SKVOZA VOICE"
            },
            27.,
            36.,
            25.,
            2,
            INK,
        );
        self.cv.rect([28., 70., 420., 1.], 0., EDGE);
        self.link(a, Action::Dismiss, [432., 11., 32., 32.]);
        self.cv.line(&[(443., 22.), (453., 32.)], 1.6, SECONDARY);
        self.cv.line(&[(453., 22.), (443., 32.)], 1.6, SECONDARY);
    }
    fn field(&mut self, a: &App, act: Action, r: Area, active: bool) {
        let hovered = a.prefs.over == Some(act);
        let edge = if a.prefs.focus == Some(act) {
            FOCUS
        } else if active {
            a.tint()
        } else if hovered {
            0x686e76
        } else {
            0x42464c
        };
        self.cv.rect(r, 8., edge);
        self.cv.rect(
            [r[0] + 1., r[1] + 1., r[2] - 2., r[3] - 2.],
            7.,
            if active {
                mix(PAPER, a.tint(), 0.07)
            } else if hovered {
                0x292d32
            } else {
                0x202327
            },
        );
    }
    fn choice(&mut self, a: &App, act: Action, r: Area, label: &str, on: bool) {
        let over = a.prefs.over == Some(act);
        let focused = a.prefs.focus == Some(act);
        self.glow(r, 6., focused, FOCUS);
        let mut area = r;
        let color = if on {
            let tint = a.tint();
            self.cv
                .rect(r, 6., mix(PAPER, tint, if over { 0.20 } else { 0.14 }));
            let x = r[0] + (r[2] - self.text_width(label, 14., 1) - 19.) / 2.;
            let y = r[1] + r[3] * 0.5;
            self.cv
                .line(&[(x, y), (x + 3.5, y + 3.5), (x + 10., y - 3.5)], 1.8, tint);
            area[0] += 9.5;
            tint
        } else {
            if over || focused {
                self.cv.rect(r, 6., 0x303338);
            }
            if over { INK } else { SECONDARY }
        };
        self.center(label, area, 14., 1, color);
    }
    fn switch(&mut self, a: &App, act: Action, on: bool, y: f32) {
        let hover = a.prefs.over.is_some_and(|v| same(v, act));
        self.glow(
            [400., y - 15., 50., 30.],
            15.,
            a.prefs.focus.is_some_and(|v| same(v, act)),
            FOCUS,
        );
        let bg = if on { a.tint() } else { 0x575e66 };
        self.cv.rect(
            [402., y - 13., 46., 26.],
            13.,
            if hover { mix(bg, 0xffffff, 0.18) } else { bg },
        );
        self.cv.rect(
            [if on { 425. } else { 405. }, y - 10., 20., 20.],
            10.,
            if on { PAPER } else { INK },
        );
    }
    fn mic_selector(&mut self, a: &App) {
        let open = matches!(a.prefs.edit, Edit::Mics(_));
        self.text("Микрофон", 28., 97., 15., 1, INK);
        self.field(a, Action::Microphones, INPUT, open);
        let device = a.sources.iter().find(|d| d.id == a.source.id);
        let missing = device.is_none() && !a.source.id.is_empty() && a.fetching.is_none();
        let name = if missing {
            format!("Отключён · {}", a.source.name)
        } else if let Some(device) = device {
            device.name.clone()
        } else if !a.source.id.is_empty() {
            a.source.name.clone()
        } else {
            "Системный микрофон".into()
        };
        let tint = if missing { WARNING } else { a.tint() };
        for (i, h) in [2., 5., 8., 4., 2.].into_iter().enumerate() {
            let x = 43. + i as f32 * 3.5;
            self.cv.line(&[(x, 135. - h), (x, 135. + h)], 1.9, tint);
        }
        let text = self.fit(&name, 14., 0, 339.);
        self.text(
            &text,
            70.,
            135.,
            14.,
            0,
            if missing { WARNING } else { INK },
        );
        let d = if open { -2. } else { 2. };
        self.cv.line(
            &[(419., 135. - d), (424., 135. + d), (429., 135. - d)],
            1.6,
            SECONDARY,
        );
    }
    fn dropdown(&mut self, a: &App) {
        let Edit::Mics(current) = a.prefs.edit else {
            return;
        };
        let first = current / VISIBLE * VISIBLE;
        let n = a.sources.len();
        let rows = (n.saturating_sub(first)).clamp(1, VISIBLE);
        let h = 8. + 42. * rows as f32 + if n > VISIBLE { 34. } else { 0. };
        // Outside the picker a click only dismisses it. Subdue the controls it covers.
        let width = self.cv.pix.width() as usize;
        let edge = (159. * self.cv.s) as usize;
        for row in self
            .cv
            .pix
            .data_mut()
            .chunks_exact_mut(width * 4)
            .skip(edge)
        {
            for pixel in row.as_chunks_mut::<4>().0 {
                for (k, c) in [23u8, 25, 28].into_iter().enumerate() {
                    pixel[k] = ((pixel[k] as u16 * 4 + c as u16 * 6) / 10) as u8;
                }
            }
        }
        let bottom = 162. + h;
        let clear_to = match bottom as u32 {
            201..=244 => 250.,
            245..=259 => 259.,
            272..=306 => 309.,
            325..=378 => 380.,
            387..=425 => 427.,
            _ => bottom,
        };
        self.cv
            .rect([26., 161., 424., (clear_to - 161.).max(1.)], 0., PAPER);
        self.cv.rect([28., 162., 420., h], 9., 0x50565c);
        self.cv.rect([29., 163., 418., h - 2.], 8., 0x222529);
        if n == 0 {
            self.text(
                if a.fetching.is_some() {
                    "Поиск микрофонов…"
                } else {
                    "Не удалось получить список"
                },
                44.,
                187.,
                14.,
                0,
                SECONDARY,
            );
            return;
        }
        for (row, d) in a.sources.iter().skip(first).take(VISIBLE).enumerate() {
            let i = first + row;
            let y = 187. + row as f32 * 42.;
            let selected = d.id == a.source.id;
            let hovered = a.prefs.over == Some(Action::SelectMic(i));
            if hovered || (i == current && !matches!(a.prefs.over, Some(Action::SelectMic(_)))) {
                self.cv.rect(
                    [32., y - 20., 412., 40.],
                    6.,
                    if selected {
                        mix(PAPER, a.tint(), 0.14)
                    } else {
                        0x363b40
                    },
                );
            }
            if selected {
                self.cv
                    .line(&[(45., y), (49., y + 4.), (56., y - 4.)], 1.8, a.tint());
            }
            let t = self.fit(&d.name, 14., 0, 365.);
            self.text(&t, 68., y, 14., 0, if selected { a.tint() } else { INK });
        }
        if n > VISIBLE {
            let y = 166. + rows as f32 * 42. + 17.;
            self.text(
                &format!("{}–{} из {}", first + 1, (first + VISIBLE).min(n), n),
                45.,
                y,
                13.,
                0,
                SECONDARY,
            );
            for (x, d, enabled) in [(372., -1., first > 0), (419., 1., first + VISIBLE < n)] {
                let act = if d < 0. {
                    Action::PrevPage
                } else {
                    Action::NextPage
                };
                if enabled && a.prefs.over == Some(act) {
                    self.cv.rect([x - 18., y - 15., 36., 30.], 6., 0x383c42);
                }
                self.cv.line(
                    &[(x - d * 2., y - 4.), (x + d * 2., y), (x - d * 2., y + 4.)],
                    1.7,
                    if enabled { INK } else { 0x606469 },
                );
            }
        }
    }
    fn shortcut_field(&mut self, a: &App, act: Action, area: Area, label: &str, color: u32) {
        let capturing = a.prefs.edit == Edit::Capture(act);
        self.field(a, act, area, capturing);
        if capturing {
            let prompt = if cfg!(windows) {
                "Нажмите и отпустите"
            } else {
                "Нажмите клавиши…"
            };
            self.center(prompt, area, 14., 3, a.tint());
            return;
        }
        let y = area[1] + area[3] / 2.;
        let size = (14. * 205. / self.text_width(label, 14., 3)).clamp(10.5, 14.);
        let value = self.fit(label, size, 3, 206.);
        self.text(&value, 207., y, size, 3, color);
        self.cv.line(
            &[
                (420., y + 3.),
                (429., y - 6.),
                (432., y - 3.),
                (423., y + 6.),
                (419., y + 7.),
                (420., y + 3.),
            ],
            1.45,
            SECONDARY,
        );
        self.cv
            .line(&[(427., y - 4.), (430., y - 1.)], 1.35, SECONDARY);
    }
    fn body(&mut self, a: &App) {
        let tint = a.tint();
        self.mic_selector(a);
        self.text("Язык речи", 28., 182., 15., 1, INK);
        self.cv.rect([28., 199., 420., 46.], 9., 0x101215);
        for (i, name) in LANGS.iter().enumerate() {
            self.choice(a, Action::Language(i), language(i), name, i == a.lang);
        }
        if a.wayland && a.portal_label.is_none() {
            self.text("Сочетание в Wayland", 28., 271., 15., 1, INK);
            self.text("Назначьте команду", 28., 294., 13., 0, SECONDARY);
            self.text("skvoza-voice --toggle", 246., 283., 14., 3, tint);
        } else {
            let heading = if cfg!(windows) {
                "По нажатию"
            } else {
                "Горячие клавиши"
            };
            self.text(heading, 28., 271., 15., 1, INK);
            self.text(
                if a.prefs.edit == Edit::Capture(Action::Capture) {
                    "Esc для отмены"
                } else {
                    "Старт и остановка"
                },
                28.,
                293.,
                13.,
                0,
                SECONDARY,
            );
            let label = match &a.portal_label {
                Some(t) if t.is_empty() => "Назначить…".into(),
                Some(t) => t.clone(),
                None => a.key.label(),
            };
            let ink = if a.bound || a.portal_label.is_some() {
                tint
            } else {
                WARNING
            };
            self.shortcut_field(a, Action::Capture, HOTKEY, &label, ink);
        }
        #[cfg(windows)]
        {
            self.text("При удержании", 28., 327., 15., 1, INK);
            self.text(
                if a.prefs.edit == Edit::Capture(Action::CaptureHold) {
                    "Backspace — сброс"
                } else {
                    "Отпустите для ввода"
                },
                28.,
                349.,
                13.,
                0,
                SECONDARY,
            );
            let (label, ink) = match a.hold_key {
                Some(key) => (key.label(), if a.hold_bound { tint } else { WARNING }),
                None => ("Не назначено".into(), SECONDARY),
            };
            self.shortcut_field(a, Action::CaptureHold, HOLD_KEY, &label, ink);
        }
        self.cv.rect([28., 319. + HOLD_ROW, 420., 1.], 0., EDGE);
        if a.wayland {
            self.text("Вставка из буфера обмена", 28., 344., 15., 1, INK);
            self.text(
                "После диктовки нажмите Ctrl + V.",
                28.,
                366.,
                13.,
                0,
                SECONDARY,
            );
        } else {
            self.text("Вводить по ходу речи", 28., 344. + HOLD_ROW, 15., 1, INK);
            self.text(
                if cfg!(windows) && a.live {
                    "Только в режиме «По нажатию»."
                } else if a.live {
                    "Слова появляются прямо в поле ввода."
                } else {
                    "Вся фраза вводится после остановки."
                },
                28.,
                366. + HOLD_ROW,
                13.,
                0,
                SECONDARY,
            );
            self.switch(a, Action::Live(!a.live), a.live, 354. + HOLD_ROW);
        }
        if a.has_strip {
            self.text("Предлагать копирование", 28., 400. + HOLD_ROW, 15., 1, INK);
            self.text(
                if a.wayland {
                    "Если не удалось скопировать диктовку."
                } else {
                    "Если текст не удалось ввести в поле."
                },
                28.,
                422. + HOLD_ROW,
                13.,
                0,
                SECONDARY,
            );
            self.switch(
                a,
                Action::CopyPrompt(!a.copy_prompt),
                a.copy_prompt,
                410. + HOLD_ROW,
            );
        }
        #[cfg(windows)]
        {
            self.text("Приглушать другие звуки", 28., 512., 15., 1, INK);
            self.text(
                "На время записи до 20% от текущей громкости.",
                28.,
                534.,
                13.,
                0,
                SECONDARY,
            );
            self.switch(a, Action::Duck(!a.duck), a.duck, 522.);
        }
        let y = palette_y(a);
        self.text("Запускать при входе в систему", 28., y - 95., 15., 1, INK);
        self.switch(a, Action::Login(!a.login), a.login, y - 95.);
        self.cv.rect([28., y - 64., 420., 1.], 0., EDGE);
        self.text("Цвет акцента", 28., y - 38., 15., 1, INK);
        for (i, &col) in PALETTE.iter().enumerate() {
            let x = chip(i, y)[0] + 18.;
            let act = Action::Accent(col);
            let selected = a.accent == col;
            let focused = a.prefs.focus == Some(act);
            if selected || focused {
                self.cv.rect(
                    [x - 16., y - 16., 32., 32.],
                    16.,
                    if focused { FOCUS } else { col },
                );
                self.cv.rect([x - 14., y - 14., 28., 28.], 14., PAPER);
            }
            let r = if a.prefs.over == Some(act) { 13. } else { 11.5 };
            self.cv.rect([x - r, y - r, 2. * r, 2. * r], r, col);
            if selected {
                self.cv.line(
                    &[(x - 5., y), (x - 1.5, y + 3.5), (x + 5., y - 3.5)],
                    1.9,
                    PAPER,
                );
            }
        }
        let custom = if let Edit::Hex(s) = &a.prefs.edit {
            Some(s)
        } else {
            None
        };
        self.field(a, Action::CustomColor, hex_field(y), custom.is_some());
        let label = if let Some(code) = custom {
            self.text("Введите 6 знаков HEX", 300., y - 38., 13., 0, SECONDARY);
            format!("#{code:_<6}")
        } else {
            format!("#{:06X}", a.accent)
        };
        self.cv.rect([334., y - 8., 16., 16.], 4., 0x626568);
        self.cv.rect([335., y - 7., 14., 14.], 3., a.accent);
        self.text(&label, 361., y, 14., 3, INK);
        if extra(a) > 0 {
            if !a.status.is_empty() || (!a.wayland && !a.bound) {
                let t = if a.status.is_empty() {
                    "Сочетание недоступно. Назначьте другое.".into()
                } else {
                    a.status.replace(['\n', '\r'], " ")
                };
                let t = self.fit(&t, 13., 1, 418.);
                self.text(
                    &t,
                    28.,
                    y + 46.,
                    13.,
                    1,
                    if a.mode == Mode::Copied { INK } else { WARNING },
                );
            } else {
                self.link(a, Action::Copy, copy_link(y));
                self.text("Скопировать последнюю диктовку", 29., y + 45., 14., 1, INK);
            }
        }
        if a.pinned.is_some() && a.has_strip {
            let y = y + 51. + extra(a) as f32;
            self.text("Индикатор закреплён", 28., y, 14., 1, INK);
            self.link(a, Action::ResetPosition, [323., y - 18., 126., 37.]);
            self.cv
                .line(&[(343., y - 4.), (339., y), (343., y + 4.)], 1.6, tint);
            self.cv
                .line(&[(339., y), (350., y), (350., y - 5.)], 1.6, tint);
            self.text("К курсору", 361., y, 14., 1, tint);
        }
    }
    fn link(&mut self, a: &App, act: Action, b: Area) {
        let focus = a.prefs.focus == Some(act);
        self.glow(b, 7., focus, FOCUS);
        if focus || a.prefs.over == Some(act) {
            self.cv.rect(
                b,
                7.,
                if a.prefs.pressed == Some(act) {
                    EDGE
                } else {
                    SOFT
                },
            );
        }
    }
    fn footer(&mut self, a: &App) {
        let y = height(a) as f32 - 30.;
        self.cv.rect([0., y - 31., 476., 1.], 0., EDGE);
        let area = [20., y - 20., 260., 40.];
        self.link(a, Action::History, area);
        let tint = a.tint();
        let mut clock = PathBuilder::new();
        clock.push_circle(39., y, 8.5);
        self.stroke(clock, 1.55, tint);
        self.cv
            .line(&[(39., y - 4.5), (39., y), (42.5, y + 2.)], 1.6, tint);
        self.text("История диктовок", 57., y, 14., 1, INK);
        let count = if a.history.error.is_some() {
            "!".into()
        } else if a.history.enabled {
            a.history.items.len().to_string()
        } else {
            "Выкл".into()
        };
        let badge = [196., y - 11., 48., 22.];
        self.cv.rect(
            badge,
            7.,
            if a.history.enabled {
                mix(PAPER, tint, 0.12)
            } else {
                SOFT
            },
        );
        self.center(
            &count,
            badge,
            12.,
            1,
            if a.history.error.is_some() {
                WARNING
            } else if a.history.enabled {
                tint
            } else {
                SECONDARY
            },
        );
        self.link(a, Action::Quit, [359., y - 19., 99., 38.]);
        self.text("Выйти", 373., y, 14., 1, SECONDARY);
        self.cv.line(
            &[
                (436., y - 7.),
                (431., y - 7.),
                (431., y + 7.),
                (436., y + 7.),
            ],
            1.55,
            SECONDARY,
        );
        self.cv.line(&[(436., y), (447., y)], 1.55, SECONDARY);
        self.cv.line(
            &[(443., y - 4.), (447., y), (443., y + 4.)],
            1.55,
            SECONDARY,
        );
    }
}

pub fn render(a: &App, s: f32) -> Pixmap {
    let mut art = Art::new(WIDTH, height(a), s);
    art.cv.pix.fill(super::ui::color(PAPER));
    art.header(a);
    if a.prefs.archive.open {
        archive::render(&mut art, a);
        return art.cv.pix;
    }
    art.body(a);
    art.footer(a);
    art.dropdown(a);
    art.cv.pix
}

#[cfg(test)]
mod tests {
    use super::super::tests::Mock;
    use super::*;
    #[test]
    fn long_device_labels_fit_on_unicode_boundaries() {
        let art = Art::new(1, 1, 1.);
        let short = "Микрофон · USB";
        assert_eq!(art.fit(short, 14., 1, art.text_width(short, 14., 1)), short);
        assert_eq!(art.fit("", 14., 1, 80.), "");
        let long = "Гарнітура 🎙 ".repeat(100);
        let fit = art.fit(&long, 14., 1, 120.);
        assert!(long.starts_with(fit.strip_suffix('…').unwrap()));
        assert!(art.text_width(&fit, 14., 1) <= 120.);
    }
    #[test]
    fn settings_interaction() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        assert!(!a.prefs.open);
        a.act(Action::Settings, &mut os);
        assert!(a.prefs.open);
        assert_eq!(input(&mut a, Input::Down, 214., 221.), None);
        assert_eq!(
            input(&mut a, Input::Up, 215., 221.),
            Some(Action::Language(1))
        );
        assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        assert_eq!(
            input(&mut a, Input::Right, 0., 0.),
            Some(Action::Language(1))
        );
        assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        assert_eq!(input(&mut a, Input::Activate, 0., 0.), None);
        assert!(a.prefs.capturing());
        let k = Chord { key: 81, mods: 3 };
        let act = input(&mut a, Input::Keys(k), 0., 0.).unwrap();
        assert_eq!(act, Action::Key(k));
        a.act(act, &mut os);
        assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        #[cfg(windows)]
        {
            assert_eq!(a.prefs.focus, Some(Action::CaptureHold));
            assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        }
        assert_eq!(
            input(&mut a, Input::Activate, 0., 0.),
            Some(Action::Live(false))
        );
        assert_eq!(input(&mut a, Input::Next, 0., 0.), None);
        for on in [true, false] {
            let toggle = input(&mut a, Input::Activate, 0., 0.).unwrap();
            assert_eq!(toggle, Action::CopyPrompt(on));
            a.act(toggle, &mut os);
            assert_eq!(a.copy_prompt, on);
        }
        assert_eq!(input(&mut a, Input::Escape, 0., 0.), Some(Action::Dismiss));
        a.act(Action::Dismiss, &mut os);
        assert!(!a.prefs.open && !a.quit);
    }
    #[test]
    fn return_indicator_to_cursor() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        a.act(Action::Settings, &mut os);
        a.pinned = Some((78, 120));
        assert_eq!(height(&a), BASE + 48);
        let reset_y = palette_y(&a) + 51.;
        input(&mut a, Input::Down, 401., reset_y);
        let reset = input(&mut a, Input::Up, 401., reset_y).unwrap();
        assert_eq!(reset, Action::ResetPosition);
        a.act(reset, &mut os);
        assert!(a.pinned.is_none());
        assert_eq!(height(&a), BASE);
    }
    #[test]
    fn palette_hex_and_microphone() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        a.act(Action::Settings, &mut os);
        let click = |a: &mut App, x: f32, y: f32| {
            input(a, Input::Down, x, y);
            input(a, Input::Up, x, y)
        };
        let act = click(&mut a, 420., 410. + HOLD_ROW).unwrap();
        assert_eq!(act, Action::CopyPrompt(true));
        a.act(act, &mut os);
        assert!(a.copy_prompt && !a.login);
        let y = palette_y(&a);
        let act = click(&mut a, 164., y).unwrap();
        a.act(act, &mut os);
        assert_eq!(a.accent, PALETTE[3]);
        assert!(click(&mut a, 376., y + 2.).is_none());
        for v in b"1100AA" {
            if let Some(action) = input(
                &mut a,
                Input::Keys(Chord {
                    key: *v as u16,
                    mods: 0,
                }),
                0.,
                0.,
            ) {
                a.act(action, &mut os);
            }
        }
        assert_eq!(a.accent, 0x1100aa);
        assert!(luminance(a.tint()) >= 0.36);
        let act = click(&mut a, 420., y - 95.).unwrap();
        a.act(act, &mut os);
        assert!(a.login);
        a.sources = (0..9)
            .map(|i| Source {
                id: i.to_string(),
                name: format!("Mic {i}"),
            })
            .collect();
        let action = click(&mut a, 400., 135.).unwrap();
        a.act(action, &mut os);
        assert!(click(&mut a, 420., 394.).is_none());
        let action = click(&mut a, 74., 229.).unwrap();
        a.act(action, &mut os);
        assert_eq!(a.source.id, "6");
        let open = click(&mut a, 400., 135.).unwrap();
        a.act(open, &mut os);
        assert!(click(&mut a, 374., 351.).is_none());
        assert!(matches!(a.prefs.edit, Edit::Mics(0)));
    }
    #[test]
    fn history_browser_and_limit_controls() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        a.act(Action::Settings, &mut os);
        let click = |a: &mut App, os: &mut Mock, x: f32, y: f32| {
            input(a, Input::Down, x, y);
            if let Some(action) = input(a, Input::Up, x, y) {
                a.act(action, os);
            }
        };
        let bottom = height(&a) as f32 - 30.;
        click(&mut a, &mut os, 88., bottom);
        assert!(a.prefs.archive.open && !a.history.enabled);
        click(&mut a, &mut os, 420., 104.);
        assert!(a.history.enabled);
        for _ in 0..2 {
            for text in [
                "Завтра в три часа встреча в офисе.",
                "Купить кофе, молоко и свежий хлеб.",
                "Пожалуйста, пришли мне последнюю версию документа до пятницы.",
                "Напомни позвонить в мастерскую.",
                "Проверка голосового ввода. Всё работает.",
            ] {
                a.history.push(text);
            }
        }
        if let Some(dir) = std::env::var_os("GOVORI_PREVIEW") {
            render(&a, 1.)
                .save_png(std::path::PathBuf::from(dir).join("history.png"))
                .unwrap();
        }
        input(&mut a, Input::Move, 393., 266.);
        assert_eq!(
            a.prefs.over,
            Some(Action::Archive(archive::Command::Copy(0)))
        );
        if let Some(dir) = std::env::var_os("GOVORI_PREVIEW") {
            render(&a, 1.)
                .save_png(std::path::PathBuf::from(dir).join("history-tip.png"))
                .unwrap();
        }
        click(&mut a, &mut os, 393., 266.);
        input(&mut a, Input::Move, 434., 266.);
        assert_eq!(
            a.prefs.over,
            Some(Action::Archive(archive::Command::Remove(0)))
        );
        click(&mut a, &mut os, 430., 590.);
        click(&mut a, &mut os, 110., 250.);
        assert!(
            controls(&a)
                .iter()
                .any(|(act, _)| *act == Action::Archive(archive::Command::Copy(5)))
        );
        click(&mut a, &mut os, 57., 651.);
        click(&mut a, &mut os, 324., 162.);
        for key in [54, 13] {
            if let Some(action) = input(&mut a, Input::Keys(Chord { key, mods: 0 }), 0., 0.) {
                a.act(action, &mut os);
            }
        }
        assert!(a.prefs.archive.confirming());
        click(&mut a, &mut os, 375., 650.);
        assert_eq!(a.history.limit, 6);
        assert_eq!(a.history.items.len(), 6);
        assert!(a.config().contains("history 1\nhistory_limit 6\n"));
        click(&mut a, &mut os, 410., 100.);
        a.history.push("Не добавлять");
        assert!(!a.history.enabled && a.history.items.len() == 6);
        click(&mut a, &mut os, 400., 650.);
        click(&mut a, &mut os, 400., 650.);
        assert!(a.history.items.is_empty());
    }
    #[cfg(windows)]
    #[test]
    fn shortcuts_remain_distinct_on_edit_and_reload() {
        use super::super::{custom_hold_key, custom_key};
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        let primary = a.key;
        let hold = Chord { mods: 0, key: 119 };
        a.act(Action::HoldKey(Some(hold)), &mut os);
        a.act(Action::Key(hold), &mut os);
        assert!(!a.status.is_empty());
        assert_eq!(a.key, primary);
        assert_eq!(custom_key(&a.config()), Some(primary));
        assert_eq!(custom_hold_key(&a.config(), primary), Some(hold));
        assert_eq!(custom_hold_key(&a.config(), hold), None);
        a.act(Action::HoldKey(Some(Chord { mods: 0, key: 165 })), &mut os);
        assert!(!a.status.is_empty());
        assert_eq!(a.hold_key, Some(hold));
        a.act(Action::Settings, &mut os);
        activate(&mut a, Action::Capture);
        let alt = Chord { mods: 0, key: 164 };
        assert_eq!(input(&mut a, Input::Keys(alt), 0., 0.), None);
        assert!(a.prefs.capturing());
        activate(&mut a, Action::CaptureHold);
        assert_eq!(
            input(&mut a, Input::Keys(alt), 0., 0.),
            Some(Action::HoldKey(Some(alt)))
        );
    }
    #[cfg(windows)]
    #[test]
    fn windows_recording_options_are_opt_in() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        let toggle = Chord { mods: 2, key: 164 };
        let alt = Chord { mods: 0, key: 164 };
        assert_eq!(a.hold_key, None);
        assert!(a.live_input() && !a.duck);
        assert_eq!(
            super::super::custom_hold_key("0 1 1\nhold 1\n", toggle),
            None
        );
        a.act(Action::Settings, &mut os);
        a.act(Action::Key(toggle), &mut os);
        input(&mut a, Input::Down, 415., 337.);
        input(&mut a, Input::Up, 415., 337.);
        assert!(a.prefs.capturing());
        let action = input(&mut a, Input::Keys(alt), 0., 0.).unwrap();
        assert_eq!(action, Action::HoldKey(Some(alt)));
        a.act(action, &mut os);
        input(&mut a, Input::Down, 415., 522.);
        let action = input(&mut a, Input::Up, 415., 522.).unwrap();
        a.act(action, &mut os);
        assert!(a.duck && a.live_input());
        assert_eq!(
            super::super::custom_hold_key(&a.config(), toggle),
            Some(alt)
        );
        assert!(a.config().contains("hold_chord 0 164\nduck 1\n"));
        if let Some(dir) = std::env::var_os("GOVORI_PREVIEW") {
            render(&a, 1.)
                .save_png(std::path::PathBuf::from(dir).join("hold.png"))
                .unwrap();
        }
        a.act(Action::HoldKey(Some(toggle)), &mut os);
        assert_eq!(a.hold_key, Some(alt));
        assert!(!a.status.is_empty());
        activate(&mut a, Action::CaptureHold);
        input(&mut a, Input::Escape, 0., 0.);
        assert_eq!(a.hold_key, Some(alt));
        activate(&mut a, Action::CaptureHold);
        let clear = input(&mut a, Input::Keys(Chord { mods: 0, key: 8 }), 0., 0.).unwrap();
        a.act(clear, &mut os);
        assert_eq!(a.hold_key, None);
        assert_eq!(a.key, toggle);
        assert!(!a.config().contains("hold"));
    }
    #[test]
    fn settings_pixels() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        a.act(Action::Settings, &mut os);
        assert_eq!(render(&a, 1.).width(), WIDTH);
        let Ok(dir) = std::env::var("GOVORI_PREVIEW") else {
            return;
        };
        let path = std::path::Path::new(&dir);
        for (name, scale) in [("settings", 1.), ("settings125", 1.25), ("settings2", 2.)] {
            render(&a, scale)
                .save_png(path.join(format!("{name}.png")))
                .unwrap();
        }
        a.sources = vec![
            Source {
                id: String::new(),
                name: "Системный · Microphone (USB Audio)".into(),
            },
            Source {
                id: "dev1".into(),
                name: "Microphone (USB Audio)".into(),
            },
            Source {
                id: "dev2".into(),
                name: "Микрофон гарнитуры Bluetooth".into(),
            },
        ];
        a.prefs.edit = Edit::Mics(0);
        render(&a, 1.)
            .save_png(path.join("mic-options.png"))
            .unwrap();
        a.sources.resize(
            7,
            Source {
                id: "dev3".into(),
                name: "Конденсаторный микрофон USB".into(),
            },
        );
        a.prefs.edit = Edit::Mics(5);
        render(&a, 1.).save_png(path.join("mic-more.png")).unwrap();
        a.prefs.edit = Edit::Capture(Action::Capture);
        render(&a, 1.).save_png(path.join("key-input.png")).unwrap();
        a.prefs.edit = Edit::Hex("42AF".into());
        render(&a, 1.).save_png(path.join("hex-input.png")).unwrap();
        a.prefs.edit = Edit::Idle;
        a.pinned = Some((45, 21));
        render(&a, 1.).save_png(path.join("pinned.png")).unwrap();
        a.live = false;
        a.key = Chord { mods: 3, key: 81 };
        a.accent = PALETTE[3];
        a.login = true;
        a.copy_prompt = true;
        a.lang = 2;
        a.last_text = "sample".into();
        a.prefs.focus = Some(Action::Capture);
        render(&a, 1.).save_png(path.join("changed.png")).unwrap();
        a.status = "Сочетание занято. Выберите другое".into();
        render(&a, 1.).save_png(path.join("conflict.png")).unwrap();
        a.prefs.focus = None;
        a.wayland = true;
        a.has_strip = false;
        a.status.clear();
        a.last_text.clear();
        render(&a, 1.).save_png(path.join("wl.png")).unwrap();
    }
}
