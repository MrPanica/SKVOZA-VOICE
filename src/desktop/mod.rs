mod audio;
mod history;
mod shortcut;
mod startup;
use shortcut::{Chord, preset};
mod preferences;
mod ui;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{alert, run};
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::run;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::run;

use audio::{Event, Recording};
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

mod menu;
use menu::Menu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Settings,
    Dismiss,
    ResetPosition,
    Toggle,
    Cancel,
    Hide,
    Key(Chord),
    Capture,
    Microphones,
    SelectMic(usize),
    PrevPage,
    NextPage,
    Login(bool),
    Accent(u32),
    CustomColor,
    Language(usize),
    Live(bool),
    CopyPrompt(bool),
    Copy,
    #[cfg(windows)]
    CaptureHold,
    #[cfg(windows)]
    HoldKey(Option<Chord>),
    #[cfg(windows)]
    BeginHold,
    #[cfg(windows)]
    Duck(bool),
    History,
    Archive(preferences::archive::Command),
    Quit,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    Opening,
    Live,
    Busy,
    Notice,
    Copied,
    Manual,
}
impl Mode {
    fn active(self) -> bool {
        matches!(self, Self::Opening | Self::Live | Self::Busy)
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Focus(u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum InputMode {
    #[default]
    Append,
    Editable,
    Blocked,
}

#[derive(Debug)]
enum WriteError {
    /// The editor has not confirmed the previous text. No input was sent.
    #[cfg(any(windows, test))]
    Unconfirmed,
    Failed(&'static str),
}

impl From<&'static str> for WriteError {
    fn from(reason: &'static str) -> Self {
        Self::Failed(reason)
    }
}

trait System {
    fn bind(&mut self, index: Chord) -> bool;
    #[cfg(windows)]
    fn bind_hold(&mut self, key: Option<Chord>) -> bool;
    fn escape(&mut self, on: bool);
    fn focus(&self) -> Focus;
    fn modifiers(&self) -> bool;
    fn begin(&mut self) -> InputMode {
        InputMode::Append
    }
    fn end(&mut self) {}
    fn revise(&mut self, _old: &str, _new: &str) -> Result<(), WriteError> {
        Err("Поле изменилось".into())
    }
    fn insert(&mut self, text: &str) -> Result<(), &'static str>;
    fn copy(&mut self, text: &str) -> Result<(), &'static str> {
        arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(text))
            .map_err(|_| "Буфер обмена недоступен")
    }
    fn has_strip(&self) -> bool {
        true
    }
    fn wayland(&self) -> bool {
        false
    }
}

fn prefs_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    #[cfg(windows)]
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(target_os = "linux")]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    Some(dir.join("SKVOZA VOICE").join("settings"))
}

fn settings(s: &str) -> (usize, usize, bool) {
    let mut it = s.split_ascii_whitespace();
    let mut next = || {
        it.next()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v < 3)
            .unwrap_or(0)
    };
    (next(), next(), it.next() != Some("0"))
}

fn option<'a>(data: &'a str, name: &str) -> Option<&'a str> {
    data.lines()
        .skip(1)
        .find_map(|s| s.strip_prefix(name))
        .filter(|s| s.len() <= 4096)
}
fn read_copy_prompt(data: &str) -> bool {
    option(data, "copy_prompt ") == Some("1")
}
fn read_chord(data: &str, name: &str) -> Option<Chord> {
    let mut fields = option(data, name)?.split_ascii_whitespace();
    Some(Chord {
        mods: fields.next()?.parse().ok()?,
        key: fields.next()?.parse().ok()?,
    })
}
fn custom_key(data: &str) -> Option<Chord> {
    read_chord(data, "chord ").filter(|key| key.valid())
}
#[cfg(windows)]
fn custom_hold_key(data: &str, toggle: Chord) -> Option<Chord> {
    read_chord(data, "hold_chord ").filter(|key| key.hold_valid() && *key != toggle)
}
fn read_source(data: &str) -> audio::Source {
    audio::Source {
        id: option(data, "source ").unwrap_or_default().into(),
        name: option(data, "name ").unwrap_or_default().into(),
    }
}
fn read_accent(data: &str) -> u32 {
    option(data, "accent ")
        .filter(|s| s.len() == 6)
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .unwrap_or(preferences::MINT)
}
type Position = (i32, i32);
fn stored_position(s: &str) -> Option<Position> {
    let mut fields = s.lines().next()?.split_ascii_whitespace().skip(3);
    let read = |s: &str| {
        s.parse::<i32>()
            .ok()
            .filter(|v| (-1_000_000..=1_000_000).contains(v))
    };
    Some((read(fields.next()?)?, read(fields.next()?)?))
}
fn load_settings(path: &std::path::Path) -> (String, bool) {
    if let Ok(data) = std::fs::read_to_string(path) {
        return (data, false);
    }
    let legacy = path
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(|root| std::fs::read_to_string(root.join("Govori").join("settings")).ok());
    (legacy.unwrap_or_default(), true)
}

struct Drag {
    origin: Position,
    start: Position,
    threshold: i32,
    moved: bool,
    action: Option<Action>,
}
struct App {
    pinned: Option<Position>,
    drag: Option<Drag>,
    meter: ui::Meter,
    prefs: preferences::Panel,
    mode: Mode,
    lang: usize,
    key: Chord,
    accent: u32,
    login: bool,
    source: audio::Source,
    sources: Vec<audio::Source>,
    fetching: Option<std::sync::mpsc::Receiver<Vec<audio::Source>>>,
    bound: bool,
    live: bool,
    copy_prompt: bool,
    #[cfg(windows)]
    hold_key: Option<Chord>,
    #[cfg(windows)]
    hold_bound: bool,
    holding: bool,
    #[cfg(windows)]
    duck: bool,
    history: history::History,
    wayland: bool,
    portal_label: Option<String>,
    #[cfg(target_os = "linux")]
    configure_portal: bool,
    has_strip: bool,
    escape: bool,
    recording: Option<Recording>,
    anchor: Focus,
    changed_focus: bool,
    started_wait: Instant,
    last_text: String,
    last_time: Instant,
    pending: bool,
    draft: String,
    confirmed: String,
    written: String,
    input: InputMode,
    last_write: Option<Instant>,
    recheck_at: Option<Instant>,
    status: String,
    expires: Option<Instant>,
    dirty: bool,
    quit: bool,
    hover: Option<Action>,
}
impl App {
    fn live_input(&self) -> bool {
        self.live && !self.wayland && !self.holding
    }
    fn new(os: &mut impl System) -> Self {
        let (data, first) = prefs_path()
            .as_deref()
            .map(load_settings)
            .unwrap_or_default();
        let (lang, legacy, live) = settings(data.lines().next().unwrap_or_default());
        let wayland = os.wayland();
        let key = custom_key(&data).unwrap_or_else(|| preset(legacy));
        let bound = !wayland && os.bind(key);
        #[cfg(windows)]
        let hold_key = custom_hold_key(&data, key);
        #[cfg(windows)]
        let hold_bound = hold_key.is_none() || os.bind_hold(hold_key);
        let t = Instant::now();
        let _ = std::thread::Builder::new()
            .stack_size(12 * 1024 * 1024)
            .spawn(|| {
                let _ = skvoza_voice::models();
            });
        let mut app = Self {
            pinned: stored_position(&data),
            drag: None,
            meter: ui::Meter::new(t),
            prefs: Default::default(),
            mode: Mode::Hidden,
            lang,
            key,
            accent: read_accent(&data),
            source: read_source(&data),
            sources: vec![],
            fetching: None,
            login: startup::current(),
            bound,
            live,
            copy_prompt: read_copy_prompt(&data),
            #[cfg(windows)]
            hold_key,
            #[cfg(windows)]
            hold_bound,
            holding: false,
            #[cfg(windows)]
            duck: option(&data, "duck ") == Some("1"),
            history: history::History::load(
                &data,
                prefs_path().map(|p| p.with_file_name("history.dat")),
            ),
            wayland,
            portal_label: None,
            #[cfg(target_os = "linux")]
            configure_portal: false,
            has_strip: os.has_strip(),
            escape: false,
            recording: None,
            anchor: Focus::default(),
            changed_focus: false,
            started_wait: t,
            last_text: String::new(),
            last_time: t,
            pending: false,
            draft: String::new(),
            confirmed: String::new(),
            written: String::new(),
            input: InputMode::Append,
            last_write: None,
            recheck_at: None,
            status: String::new(),
            expires: None,
            dirty: true,
            quit: false,
            hover: None,
        };
        #[cfg(windows)]
        if !hold_bound {
            app.status = "Клавиша для удержания занята. Выберите другую".into();
            app.show_preferences();
        }
        if first || (!wayland && !bound) {
            app.show_preferences();
            if first {
                app.save();
            }
        }
        app
    }
    fn show_preferences(&mut self) {
        self.prefs.show();
        self.login = startup::current();
        self.refresh_sources();
    }
    fn refresh_sources(&mut self) {
        if cfg!(test) || self.fetching.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.fetching = Some(rx);
        let _ = std::thread::Builder::new()
            .name("input-devices".into())
            .spawn(move || {
                let _ = tx.send(audio::sources());
            });
    }
    fn collect_sources(&mut self) {
        if let Some(rx) = &self.fetching {
            match rx.try_recv() {
                Ok(list) => {
                    if self.sources != list {
                        self.sources = list;
                        self.prefs.sources_changed(&self.sources, &self.source.id);
                    }
                    self.dirty = true;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
            self.fetching = None;
            self.dirty = true;
        }
    }
    fn config(&self) -> String {
        let legacy = (0..3).find(|&n| preset(n) == self.key).unwrap_or(0);
        let xy = self
            .pinned
            .map(|(x, y)| format!(" {x} {y}"))
            .unwrap_or_default();
        let mut data = format!(
            "{} {} {}{}\nchord {} {}\naccent {:06X}\n",
            self.lang, legacy, self.live as u8, xy, self.key.mods, self.key.key, self.accent
        );
        data.push_str(if self.copy_prompt {
            "copy_prompt 1\n"
        } else {
            "copy_prompt 0\n"
        });
        #[cfg(windows)]
        {
            if let Some(key) = self.hold_key {
                data.push_str(&format!("hold_chord {} {}\n", key.mods, key.key));
            }
            data.push_str(&format!("duck {}\n", self.duck as u8));
        }
        data.push_str(&format!(
            "history {}\nhistory_limit {}\n",
            self.history.enabled as u8, self.history.limit
        ));
        if !self.source.id.is_empty() {
            data.push_str(&format!(
                "source {}\nname {}\n",
                self.source.id.replace(['\n', '\r'], ""),
                self.source.name.replace(['\n', '\r'], " ")
            ));
        }
        data
    }
    fn save(&mut self) {
        self.status.clear();
        if let Some(p) = prefs_path()
            && history::write_atomic(&p, self.config().as_bytes()).is_err()
        {
            if self.mode.active() {
                self.status = "Не удалось сохранить положение индикатора".into();
            } else {
                self.message("Не удалось сохранить настройки", false);
            }
        }
    }
    fn mode(&mut self, m: Mode) {
        if !matches!(m, Mode::Live | Mode::Opening) {
            self.drag = None;
        }
        if matches!(m, Mode::Opening | Mode::Live | Mode::Busy) {
            self.meter = ui::Meter::new(Instant::now());
        }
        self.mode = m;
        self.dirty = true;
        self.hover = None;
        self.expires = None;
    }
    // Coordinates come from the native desktop, including negative positions on other monitors.
    // An ordinary click is resolved on release, so a drag can never finish dictation.
    fn press(&mut self, origin: Position, start: Position, x: f32, y: f32, scale: f32) {
        let action = ui::hit(self, x, y);
        if matches!(self.mode, Mode::Opening | Mode::Live) || action.is_some() {
            self.drag = Some(Drag {
                origin,
                start,
                action,
                moved: false,
                threshold: (4. * scale).round() as i32,
            });
        }
    }
    fn motion(&mut self, screen: Position) {
        let Some(d) = &mut self.drag else { return };
        let dx = screen.0 - d.start.0;
        let dy = screen.1 - d.start.1;
        d.moved |= dx.abs().max(dy.abs()) >= d.threshold;
        if d.moved && matches!(self.mode, Mode::Opening | Mode::Live) {
            self.pinned = Some((d.origin.0 + dx, d.origin.1 + dy));
            self.dirty = true;
        }
    }
    fn release(&mut self, x: f32, y: f32) -> Option<Action> {
        let d = self.drag.take()?;
        if d.moved {
            if matches!(self.mode, Mode::Opening | Mode::Live) {
                self.save();
            }
            None
        } else {
            d.action
                .filter(|&action| ui::hit(self, x, y) == Some(action))
        }
    }
    fn point(&mut self, x: f32, y: f32) {
        let over = ui::hit(self, x, y);
        if self.hover != over {
            self.hover = over;
            self.dirty = true;
        }
    }
    fn message(&mut self, text: &str, recoverable: bool) {
        let manual = recoverable && self.copy_prompt && self.has_strip;
        self.mode(if manual { Mode::Manual } else { Mode::Notice });
        self.status = text.into();
        self.expires =
            Some(Instant::now() + Duration::from_millis(if manual { 15000 } else { 2800 }));
    }
    fn copied(&mut self) {
        self.mode(Mode::Copied);
        self.status = if self.wayland {
            "Скопировано · Ctrl + V".into()
        } else {
            "Скопировано".into()
        };
        self.expires = Some(Instant::now() + Duration::from_millis(1100));
    }
    fn stop(&mut self, os: &mut impl System) {
        self.recording = None;
        self.holding = false;
        self.pending = false;
        self.draft.clear();
        self.confirmed.clear();
        self.written.clear();
        self.last_write = None;
        self.recheck_at = None;
        self.input = InputMode::Append;
        os.end();
        if self.escape {
            os.escape(false);
            self.escape = false;
        }
    }
    fn safe(&self, os: &impl System) -> bool {
        self.anchor.0 != 0 && !self.changed_focus && os.focus() == self.anchor
    }
    fn retract(&mut self, os: &mut impl System) {
        // Never send blind Backspace or Ctrl+Z. The adapter checks the range again.
        if self.input == InputMode::Editable
            && !self.written.is_empty()
            && self.safe(os)
            && !os.modifiers()
        {
            let _ = os.revise(&self.written, "");
        }
    }
    fn act(&mut self, a: Action, os: &mut impl System) {
        use Action::*;
        self.dirty = true;
        match a {
            Settings if !self.mode.active() => {
                self.prefs.close();
                self.show_preferences();
            }
            History if !self.mode.active() => {
                self.prefs.close();
                self.prefs.show();
                self.prefs.archive.open = true;
            }
            Archive(cmd) if !self.mode.active() && self.prefs.archive.open => {
                preferences::archive::act(self, os, cmd);
            }
            Dismiss => self.prefs.close(),
            ResetPosition if !self.mode.active() => {
                self.pinned = None;
                self.save();
            }
            Quit | Cancel | Hide => {
                if matches!(self.mode, Mode::Manual | Mode::Copied) || a == Cancel {
                    self.status.clear();
                }
                if self.pending {
                    self.last_text.clear();
                }
                if self.mode.active() {
                    self.retract(os);
                }
                self.stop(os);
                self.mode(Mode::Hidden);
                self.quit = a == Quit;
            }
            #[cfg(windows)]
            BeginHold if !self.mode.active() => {
                self.holding = true;
                self.act(Toggle, os);
            }
            Toggle if self.mode == Mode::Busy => {}
            Toggle if self.recording.is_some() => {
                self.recording.as_ref().unwrap().finish();
                self.mode(Mode::Busy);
            }
            Toggle => {
                self.prefs.close();
                self.anchor = os.focus();
                self.changed_focus = false;
                self.status.clear();

                if !self.wayland && self.anchor.0 != 0 {
                    self.input = os.begin();
                    if self.input == InputMode::Blocked {
                        self.stop(os);
                        self.message("Выберите доступное поле ввода", false);
                        return;
                    }
                }
                match Recording::spawn(self.lang, self.source.id.clone(), self.live_input()) {
                    Ok(r) => {
                        self.recording = Some(r);
                        self.mode(Mode::Opening);
                        if !self.wayland {
                            os.escape(true);
                            self.escape = true;
                        }
                    }
                    Err(e) => {
                        self.stop(os);
                        self.message(&e, false);
                    }
                }
            }
            Copy if !self.mode.active() && !self.last_text.is_empty() => {
                match os.copy(&self.last_text) {
                    Ok(()) if self.mode == Mode::Manual => {
                        self.status.clear();
                        self.mode(Mode::Hidden);
                    }
                    Ok(()) => self.copied(),
                    Err(e) => self.message(e, false),
                }
            }
            Language(k) if k < 3 && !self.mode.active() => {
                self.lang = k;
                self.save();
            }
            Microphones if !self.mode.active() => {
                if self.prefs.open_mics(&self.sources, &self.source.id) {
                    self.refresh_sources();
                }
            }
            SelectMic(i) if !self.mode.active() => {
                if let Some(selected) = self.sources.get(i) {
                    self.source = selected.clone();
                    self.save();
                }
            }
            Login(enable) if !self.mode.active() => {
                self.status.clear();
                match startup::set(enable) {
                    Ok(on) => self.login = on,
                    Err(error) => {
                        self.login = startup::current();
                        self.status = error.into();
                    }
                }
            }
            Accent(value) if !self.mode.active() && value <= 0xffffff => {
                self.accent = value;
                self.save();
            }
            Key(k) if !self.mode.active() && !self.wayland => {
                self.prefs.stop_capture();
                self.status.clear();
                if !k.valid() {
                    self.status = "Добавьте Ctrl, Shift или Alt либо выберите F-клавишу".into();
                    return;
                }
                #[cfg(windows)]
                if self.hold_key == Some(k) {
                    self.status = "Это сочетание уже назначено для удержания".into();
                    return;
                }
                if self.bound && self.key == k {
                    return;
                }
                if os.bind(k) {
                    self.bound = true;
                    self.key = k;
                    self.save();
                } else {
                    self.status = "Сочетание занято или недоступно. Выберите другое".into();
                }
            }
            Live(on) if !self.mode.active() => {
                self.live = on;
                self.save();
            }
            CopyPrompt(on) if !self.mode.active() => {
                self.copy_prompt = on;
                if !on && self.mode == Mode::Manual {
                    self.mode(Mode::Hidden);
                }
                self.save();
            }
            #[cfg(windows)]
            HoldKey(key) if !self.mode.active() => {
                self.prefs.stop_capture();
                self.status.clear();
                if key == Some(self.key) {
                    self.status = "Это сочетание уже назначено для старта и остановки".into();
                } else if os.bind_hold(key) {
                    self.hold_key = key;
                    self.hold_bound = true;
                    self.save();
                } else {
                    self.status = "Сочетание занято или недоступно. Выберите другое".into();
                }
            }
            #[cfg(windows)]
            Duck(on) if !self.mode.active() => {
                self.duck = on;
                self.save();
            }
            _ => {}
        }
    }
    // Keep draining recognition events while the editor catches up. A recheck
    // always uses the latest hypothesis or final result, never a queued edit.
    fn write_latest(&mut self, os: &mut impl System) -> Option<Result<(), &'static str>> {
        let next = if self.pending {
            &self.last_text
        } else if self.input == InputMode::Editable {
            &self.draft
        } else {
            &self.confirmed
        };
        if !self.pending && (next.is_empty() || next == &self.written) {
            return None;
        }
        if !self.safe(os) {
            return Some(Err("Поле изменилось"));
        }
        if self
            .last_write
            .is_some_and(|t| t.elapsed() < Duration::from_millis(145))
            || self.recheck_at.is_some_and(|t| Instant::now() < t)
        {
            return None;
        }
        if os.modifiers() {
            return (self.pending && self.started_wait.elapsed() >= Duration::from_secs(2))
                .then_some(Err("Зажаты клавиши"));
        }
        self.recheck_at = None;
        match update(os, self.input, &self.written, next) {
            Ok(()) => {
                if !self.pending {
                    self.written.clone_from(next);
                    self.last_write = Some(Instant::now());
                }
                Some(Ok(()))
            }
            #[cfg(any(windows, test))]
            Err(WriteError::Unconfirmed) => {
                if self
                    .last_write
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(1200))
                {
                    self.recheck_at = Some(Instant::now() + Duration::from_millis(65));
                    None
                } else {
                    Some(Err("Поле изменилось"))
                }
            }
            Err(WriteError::Failed(reason)) => Some(Err(reason)),
        }
    }
    fn interrupted(&mut self, os: &mut impl System, reason: &str) {
        // A microphone/decoder error is not an explicit cancellation. Preserve
        // the text in the editor and keep the latest result available in the tray.
        let partial = if !self.draft.is_empty() {
            std::mem::take(&mut self.draft)
        } else if !self.confirmed.is_empty() {
            std::mem::take(&mut self.confirmed)
        } else {
            std::mem::take(&mut self.written)
        };
        let recover = !partial.is_empty();
        if recover {
            self.last_text = partial;
            self.last_time = Instant::now();
        }
        self.stop(os);
        self.message(reason, recover);
    }

    fn tick(&mut self, os: &mut impl System) {
        self.collect_sources();
        if !self.last_text.is_empty() && self.last_time.elapsed() > Duration::from_secs(300) {
            self.last_text.clear();
            // After a long suspend, an expired pending result must not be sent as
            // an empty replacement that deletes the verified text in the editor.
            if self.pending {
                self.stop(os);
                self.mode(Mode::Hidden);
            }
            self.dirty = true;
        }
        if self.expires.is_some_and(|t| Instant::now() >= t) {
            self.act(Action::Hide, os);
        }
        if !self.mode.active() {
            return;
        }
        if !self.changed_focus && os.focus() != self.anchor {
            self.changed_focus = true;
        }
        while let Some(rec) = self.recording.as_ref() {
            let event = match rec.rx.try_recv() {
                Ok(e) => e,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => Event::Complete(Err("Запись прервана".into())),
            };
            self.dirty = true;
            match event {
                Event::Ready if self.mode == Mode::Opening => self.mode(Mode::Live),
                Event::Ready => {}
                Event::Level(rms) => self.meter.sample(rms, Instant::now()),
                Event::Preview(t, c) => {
                    self.draft = t;
                    self.confirmed = c;
                }
                Event::Complete(result) => {
                    self.recording = None;
                    match result {
                        Ok(t) if !t.is_empty() => {
                            self.mode(Mode::Busy);
                            self.last_time = Instant::now();
                            self.started_wait = self.last_time;
                            self.last_text = t;
                            self.pending = true;
                        }
                        Err(reason) => self.interrupted(os, &reason),
                        Ok(_) => self.interrupted(os, "Речь не распознана"),
                    }
                }
            }
        }
        if self.mode.active() && self.has_strip {
            self.meter.advance(Instant::now());
            self.dirty = true;
        }
        if !self.pending {
            if self.live_input()
                && self.mode == Mode::Live
                && !self.changed_focus
                && let Some(Err(_)) = self.write_latest(os)
            {
                self.changed_focus = true;
            }
            return;
        }
        if self.wayland {
            let outcome = os.copy(&self.last_text);
            self.history.push(&self.last_text);
            self.stop(os);
            match outcome {
                Ok(()) => self.copied(),
                Err(e) => self.message(e, true),
            }
            return;
        }
        let Some(outcome) = self.write_latest(os) else {
            return;
        };
        // Only a completed dictation belongs in the archive. Cancelled or
        // interrupted drafts and transient recognition events stay out.
        self.history.push(&self.last_text);
        self.stop(os);
        match outcome {
            Err(e) if self.copy_prompt => self.message(e, true),
            _ => self.mode(Mode::Hidden),
        }
    }
}

#[cfg(any(windows, target_os = "macos", test))]
fn common_bytes(old: &str, new: &str) -> usize {
    old.chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum()
}

fn update(
    os: &mut impl System,
    mode: InputMode,
    written: &str,
    next: &str,
) -> Result<(), WriteError> {
    if mode == InputMode::Editable {
        return os.revise(written, next);
    }
    let rest = next.strip_prefix(written).ok_or("Текст изменился")?;
    if rest.is_empty() {
        return Ok(());
    }
    os.insert(rest).map_err(Into::into)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    pub(super) struct Mock {
        focus: u64,
        keys: bool,
        typed: String,
        copied: Option<String>,
    }
    impl System for Mock {
        fn bind(&mut self, _: Chord) -> bool {
            true
        }
        #[cfg(windows)]
        fn bind_hold(&mut self, key: Option<Chord>) -> bool {
            key.is_none_or(Chord::hold_valid)
        }
        fn escape(&mut self, _: bool) {}
        fn focus(&self) -> Focus {
            Focus(self.focus, 1)
        }
        fn modifiers(&self) -> bool {
            self.keys
        }
        fn revise(&mut self, old: &str, new: &str) -> Result<(), WriteError> {
            if let Some(prefix) = self.typed.strip_suffix(old) {
                self.typed = format!("{prefix}{new}");
                Ok(())
            } else {
                Err(WriteError::Unconfirmed)
            }
        }
        fn insert(&mut self, t: &str) -> Result<(), &'static str> {
            self.typed += t;
            Ok(())
        }
        fn copy(&mut self, t: &str) -> Result<(), &'static str> {
            self.copied = Some(t.into());
            Ok(())
        }
    }
    fn pending() -> (App, Mock) {
        let mut os = Mock {
            focus: 7,
            ..Default::default()
        };
        let mut app = App::new(&mut os);
        app.anchor = os.focus();
        app.mode(Mode::Busy);
        app.pending = true;
        app.last_text = "Привет".into();
        (app, os)
    }
    #[test]
    fn archive_only_records_completed_dictations_once() {
        let (mut a, mut os) = pending();
        a.history.enabled = true;
        os.keys = true;
        a.tick(&mut os);
        assert!(a.history.items.is_empty());
        a.act(Action::Cancel, &mut os);
        assert!(a.history.items.is_empty());
        let (mut a, mut os) = pending();
        a.history.enabled = true;
        a.tick(&mut os);
        a.tick(&mut os);
        assert_eq!(a.history.items, ["Привет"]);
        a.act(Action::History, &mut os);
        use preferences::archive::Command::*;
        a.act(Action::Archive(Copy(0)), &mut os);
        assert_eq!(os.copied.as_deref(), Some("Привет"));
        a.act(Action::Archive(Remove(0)), &mut os);
        assert_eq!(a.history.items.len(), 1);
        a.act(Action::Archive(Confirm), &mut os);
        assert!(a.history.items.is_empty() && a.last_text.is_empty());
    }

    #[test]
    fn focus_switch_blocks_insertion() {
        let (mut a, mut os) = pending();
        os.focus = 8;
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        assert_eq!(a.mode, Mode::Hidden);
        assert!(a.expires.is_none() && a.status.is_empty() && os.copied.is_none());
        assert!(
            a.menu()
                .iter()
                .any(|m| matches!(m, Menu::Item(_, Action::Copy, _)))
        );
        a.act(Action::Copy, &mut os);
        assert_eq!(os.copied.as_deref(), Some("Привет"));
        assert_eq!(a.mode, Mode::Copied);
    }
    #[test]
    fn copy_prompt_closes_on_click_timeout_or_disable_and_keeps_recovery() {
        for action in [
            Some(Action::Hide),
            Some(Action::Copy),
            Some(Action::CopyPrompt(false)),
            None,
        ] {
            let (mut a, mut os) = pending();
            a.copy_prompt = true;
            os.focus = 8;
            let start = Instant::now();
            a.tick(&mut os);
            assert_eq!(a.mode, Mode::Manual);
            let deadline = a.expires.unwrap();
            assert!(deadline >= start + Duration::from_secs(15));
            assert!(deadline <= Instant::now() + Duration::from_secs(15));
            assert!(os.copied.is_none());
            if let Some(act) = action {
                a.act(act, &mut os);
            } else {
                a.expires = Some(Instant::now());
                a.tick(&mut os);
            }
            assert_eq!(a.mode, Mode::Hidden);
            assert!(a.expires.is_none() && a.status.is_empty());
            assert_eq!(
                os.copied.as_deref(),
                (action == Some(Action::Copy)).then_some("Привет")
            );
            assert_eq!(a.last_text, "Привет");
            assert_eq!(a.copy_prompt, action != Some(Action::CopyPrompt(false)));
        }
    }
    #[test]
    fn enabled_prompt_stays_hidden_after_successful_input() {
        let (mut a, mut os) = pending();
        a.copy_prompt = true;
        a.tick(&mut os);
        assert_eq!(os.typed, "Привет");
        assert_eq!(a.mode, Mode::Hidden);
        assert!(os.copied.is_none());
    }
    #[test]
    fn modifiers_release_and_no_duplicate() {
        let (mut a, mut os) = pending();
        os.keys = true;
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        os.keys = false;
        a.tick(&mut os);
        a.tick(&mut os);
        assert_eq!(os.typed, "Привет");
    }
    #[test]
    fn cancel_blocks_pending() {
        let (mut a, mut os) = pending();
        a.act(Action::Cancel, &mut os);
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        assert!(a.last_text.is_empty());
    }
    #[test]
    fn expired_pending_result_preserves_editor_text() {
        let (mut a, mut os) = pending();
        a.input = InputMode::Editable;
        a.written = "При".into();
        os.typed = "До | При".into();
        a.last_time -= Duration::from_secs(301);
        a.tick(&mut os);
        assert_eq!(os.typed, "До | При");
        assert!(a.last_text.is_empty() && !a.pending);
        assert_eq!(a.mode, Mode::Hidden);
    }
    #[test]
    fn recovery_expires() {
        let (mut a, mut os) = pending();
        a.tick(&mut os);
        assert_eq!(a.last_text, "Привет");
        a.last_time -= Duration::from_secs(301);
        a.tick(&mut os);
        assert!(a.last_text.is_empty());
    }
    #[test]
    fn temporary_focus_loss_is_sticky() {
        let (mut a, mut os) = pending();
        a.copy_prompt = true;
        a.pending = false;
        os.focus = 8;
        a.tick(&mut os);
        os.focus = 7;
        a.pending = true;
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        assert_eq!(a.mode, Mode::Manual);
    }
    #[test]
    fn edits_are_live_and_only_verified_text_changes() {
        let (mut a, mut os) = pending();
        a.pending = false;
        a.mode(Mode::Live);
        a.input = InputMode::Editable;
        a.draft = "Пре".into();
        os.typed = "До · ".into();
        a.tick(&mut os);
        assert_eq!(os.typed, "До · Пре");
        a.draft = "Привет".into();
        a.last_write = None;
        a.tick(&mut os);
        assert_eq!(os.typed, "До · Привет");
        os.typed.push('!');
        a.act(Action::Cancel, &mut os);
        assert_eq!(os.typed, "До · Привет!");
    }
    #[test]
    fn delayed_editor_keeps_latest_hypothesis() {
        let (mut a, mut os) = pending();
        a.pending = false;
        a.mode(Mode::Live);
        a.input = InputMode::Editable;
        a.draft = "Скоро".into();
        a.tick(&mut os);
        let queued = std::mem::take(&mut os.typed);
        a.last_write = Some(Instant::now() - Duration::from_millis(170));
        a.draft = "Скоро начнётся".into();
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        os.typed = queued;
        assert!(a.recheck_at.is_some());
        a.recheck_at = None;
        a.draft = "Скоро начнётся встреча.".into();
        a.tick(&mut os);
        assert_eq!(os.typed, "Скоро начнётся встреча.");
    }

    #[test]
    #[ignore = "set SKVOZA_TEST_FAST_WAV to 16 kHz mono PCM16 speech"]
    fn rapid_speech_with_delayed_editor() {
        let file = std::env::var("SKVOZA_TEST_FAST_WAV").unwrap();
        let wav = hound::WavReader::open(file).unwrap();
        assert_eq!(wav.spec().sample_rate, 16000);
        assert_eq!(wav.spec().channels, 1);
        let samples: Vec<_> = wav
            .into_samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.)
            .collect();
        let mut speech = skvoza_voice::Speech::new(0).unwrap();
        let (mut a, mut os) = pending();
        a.pending = false;
        a.mode(Mode::Live);
        a.input = InputMode::Editable;
        os.typed = "До | ".into();
        let mut queued = None;
        let (mut writes, mut waits, mut age) = (0, 0, 0u64);
        for chunk in samples.chunks(640) {
            if let Some(snapshot) = speech.push_preview(chunk) {
                (a.draft, a.confirmed) = snapshot;
            }
            // Advance the editor clock in 40 ms frames without sleeping.
            age += 40;
            if age >= 360
                && let Some(delivered) = queued.take()
            {
                os.typed = delivered;
            }
            if a.last_write.is_some() {
                a.last_write = Some(Instant::now() - Duration::from_millis(age));
            }
            if let Some(t) = a.recheck_at {
                a.recheck_at = Some(t - Duration::from_millis(40));
            }
            let before = os.typed.clone();
            a.tick(&mut os);
            assert!(!a.changed_focus);
            if a.recheck_at.is_some() {
                waits += 1;
            }
            if os.typed != before {
                assert!(queued.is_none());
                queued = Some(std::mem::replace(&mut os.typed, before));
                writes += 1;
                age = 0;
            }
        }
        if let Some(delivered) = queued.take() {
            os.typed = delivered;
        }
        a.last_text = speech.finish();
        a.pending = true;
        a.last_write = Some(Instant::now() - Duration::from_millis(400));
        a.recheck_at = None;
        a.mode(Mode::Busy);
        a.tick(&mut os);
        assert_eq!(a.mode, Mode::Hidden);
        assert_eq!(os.typed, format!("До | {}", a.last_text));
        assert!(writes > 5 && waits > 0);
        println!(
            "{} words, {writes} live writes, {waits} delayed ticks, full transcript matched",
            a.last_text.split_whitespace().count()
        );
    }

    #[test]
    fn stop_during_editor_lag_waits_for_the_last_write_only() {
        let (mut a, mut os) = pending();
        a.input = InputMode::Editable;
        a.written = "При".into();
        a.last_write = Some(Instant::now() - Duration::from_millis(200));
        a.tick(&mut os);
        assert!(a.pending && a.recheck_at.is_some());
        os.typed = "До: При".into();
        a.recheck_at = None;
        a.tick(&mut os);
        a.tick(&mut os);
        assert_eq!(os.typed, "До: Привет");
        assert_eq!(a.mode, Mode::Hidden);
    }

    #[test]
    fn editor_recheck_does_not_override_real_changes() {
        for moved in [false, true] {
            let (mut a, mut os) = pending();
            a.copy_prompt = true;
            a.input = InputMode::Editable;
            a.written = "При".into();
            a.last_write = Some(Instant::now() - Duration::from_millis(150));
            a.tick(&mut os);
            assert!(a.recheck_at.is_some());
            if moved {
                os.focus += 1;
                os.typed = a.written.clone();
            } else {
                a.last_write = Some(Instant::now() - Duration::from_secs(2));
                os.typed = "Ручной ввод".into();
            }
            let before = os.typed.clone();
            a.recheck_at = None;
            a.tick(&mut os);
            assert_eq!(a.mode, Mode::Manual);
            assert_eq!(os.typed, before);
            assert_eq!(a.last_text, "Привет");
        }
    }

    #[test]
    fn interruption_preserves_draft_and_never_retracts_typed_text() {
        let (mut a, mut os) = pending();
        a.pending = false;
        a.mode(Mode::Live);
        a.input = InputMode::Editable;
        a.written = "Скоро".into();
        a.draft = "Скоро начнётся встреча".into();
        os.typed = "До: Скоро".into();
        a.interrupted(&mut os, "Микрофон отключён");
        assert_eq!(os.typed, "До: Скоро");
        assert_eq!(a.mode, Mode::Notice);
        assert_eq!(a.status, "Микрофон отключён");
        assert_eq!(a.last_text, "Скоро начнётся встреча");
        a.copy_prompt = true;
        a.draft = "Скоро".into();
        a.interrupted(&mut os, "Микрофон отключён");
        assert_eq!(a.mode, Mode::Manual);
        a.interrupted(&mut os, "Нет данных");
        assert_eq!(a.mode, Mode::Notice);
    }

    #[test]
    fn unicode_prefix_and_shorter_final() {
        assert_eq!(common_bytes("Ёж 🦔 Кот", "Ёж 🦔 К"), "Ёж 🦔 К".len());
        let (mut a, mut os) = pending();
        a.input = InputMode::Editable;
        a.written = "Привет всем".into();
        os.typed = a.written.clone();
        a.tick(&mut os);
        assert_eq!(os.typed, "Привет");
    }
    #[test]
    fn append_only_is_monotonic_and_keeps_final_punctuation() {
        let (mut a, mut os) = pending();
        a.pending = false;
        a.mode(Mode::Live);
        a.draft = "Превет, ми".into();
        a.tick(&mut os);
        assert!(os.typed.is_empty());
        a.confirmed = "Привет,".into();
        a.tick(&mut os);
        assert_eq!(os.typed, "Привет,");
        a.last_text = "Привет, мир!".into();
        a.pending = true;
        a.last_write = None;
        a.tick(&mut os);
        assert_eq!(os.typed, "Привет, мир!");
        assert_eq!(a.mode, Mode::Hidden);
    }
    #[test]
    fn menu_and_default_settings() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        assert!(a.live && a.lang == 0 && a.key == preset(0) && a.mode == Mode::Hidden);
        assert!(matches!(
            a.menu().first(),
            Some(Menu::Item(_, Action::Settings, _))
        ));
        a.act(Action::Language(1), &mut os);
        a.act(Action::Key(preset(2)), &mut os);
        a.act(Action::Live(false), &mut os);
        assert!(a.lang == 1 && a.key == preset(2) && !a.live);
        a.mode(Mode::Live);
        a.act(Action::Language(0), &mut os);
        assert_eq!(a.lang, 1);
        assert!(
            a.menu()
                .iter()
                .all(|m| !matches!(m, Menu::Item(_, Action::History, _)))
        );
    }
    #[test]
    fn position_settings() {
        assert_eq!(stored_position("2 0 1 -2740 208"), Some((-2740, 208)));
        for data in ["0 1 1", "1 0 1 ?", "0 0 0 2147483647 99"] {
            assert_eq!(stored_position(data), None);
        }
    }
    #[test]
    fn drag_preserves_recording_and_position() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        a.mode(Mode::Live);
        a.press((65, 66), (101, 86), 36., 20., 1.);
        a.motion((103, 86));
        assert_eq!(a.pinned, None);
        assert_eq!(a.release(36., 20.), Some(Action::Toggle));
        a.press((65, 66), (101, 86), 36., 20., 1.);
        a.motion((-99, 137));
        assert_eq!(a.release(36., 20.), None);
        a.act(Action::Cancel, &mut os);
        assert_eq!(a.pinned, Some((-135, 117)));
        a.act(Action::ResetPosition, &mut os);
        assert!(a.pinned.is_none());
    }
    #[test]
    fn custom_settings_roundtrip() {
        let mut os = Mock::default();
        let mut a = App::new(&mut os);
        assert!(!a.copy_prompt && !read_copy_prompt(&a.config()));
        assert!(!read_copy_prompt("0 1 1\nchord 3 81\naccent 20CCAA\n"));
        assert!(!read_copy_prompt("0 1 1\ncopy_prompt ?\n"));
        a.act(Action::CopyPrompt(true), &mut os);
        a.act(Action::Key(Chord { mods: 3, key: 81 }), &mut os);
        a.act(Action::Accent(0x20ccaa), &mut os);
        a.source = audio::Source {
            id: "wasapi:device-01".into(),
            name: "Внешний микрофон USB".into(),
        };
        a.pinned = Some((-8, 212));
        let data = a.config();
        assert!(read_copy_prompt(&data));
        a.act(Action::CopyPrompt(false), &mut os);
        assert!(!read_copy_prompt(&a.config()));
        assert_eq!(stored_position(&data), a.pinned);
        assert_eq!(read_accent(&data), a.accent);
        assert_eq!(read_source(&data), a.source);
        assert_eq!(custom_key(&data), Some(a.key));
        assert_eq!(custom_key("0 1 1\nchord 0 65"), None);
        assert_eq!(read_accent("0 1 1\naccent XXXXXX"), preferences::MINT);
        assert_eq!(read_source("0 1 1").id, "");
    }
    #[test]
    fn invalid_settings() {
        assert_eq!(settings("2 999"), (2, 0, true));
        assert_eq!(settings("-1 ?"), (0, 0, true));
        assert_eq!(settings("1 2 0"), (1, 2, false));
    }
}
