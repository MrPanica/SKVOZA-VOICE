//! Windows desktop shell. The layered popup never activates the application.
use super::{Action, App, Chord, Focus, InputMode, Menu, Mode, System, ui};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
mod duck;
mod field;
mod hold;
mod pairs;
mod settings;
#[cfg(test)]
mod smoke;

const TRAY: u32 = WM_APP + 10;
const REOPEN: u32 = WM_APP + 11;
const MENU: u32 = WM_APP + 12;
const WINDOW: *const u16 = w!("SkvozaVoice.LocalDictation.Window.1");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn alert(e: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(e).as_ptr(),
            w!("SKVOZA VOICE"),
            MB_ICONERROR,
        );
    }
}

fn gui_info() -> (HWND, GUITHREADINFO) {
    unsafe {
        let w = GetForegroundWindow();
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if !w.is_null() {
            GetGUIThreadInfo(GetWindowThreadProcessId(w, null_mut()), &mut info);
        }
        (w, info)
    }
}
fn anchor() -> POINT {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        {
            let (_, g) = gui_info();
            if !g.hwndCaret.is_null() && g.rcCaret.bottom > g.rcCaret.top {
                let mut caret = POINT {
                    x: g.rcCaret.left,
                    y: g.rcCaret.top,
                };
                if ClientToScreen(g.hwndCaret, &mut caret) != 0
                    && !MonitorFromPoint(caret, MONITOR_DEFAULTTONULL).is_null()
                {
                    p = caret;
                }
            }
        }
        p
    }
}
fn blocked_edit(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        let mut name = [0u16; 80];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), 80);
        let class = String::from_utf16_lossy(&name[..n as usize]).to_lowercase();
        (class == "edit" || class.starts_with("richedit"))
            && GetWindowLongW(hwnd, GWL_STYLE) & (ES_PASSWORD | ES_READONLY) != 0
    }
}
fn key_input(scan: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: scan,
                dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                ..Default::default()
            },
        },
    }
}

struct Win {
    prefs: settings::Window,
    hwnd: HWND,
    reg: Option<(i32, Chord)>,
    hold_reg: Option<(i32, Chord)>,
    scale: f32,
    pos: POINT,
    work: RECT,
    old: Mode,
    field: Option<field::Field>,
    icon: HICON,
}
fn raw(reg: Option<(i32, Chord)>) -> bool {
    reg.is_some_and(|(_, k)| k.uses_raw_input())
}

// Each shortcut has two IDs so a failed reassignment leaves the old one active.
// Modifier-only shortcuts share one raw input subscription for this window.
fn bind_slot(
    hwnd: HWND,
    slot: &mut Option<(i32, Chord)>,
    other: Option<(i32, Chord)>,
    base: i32,
    key: Option<Chord>,
) -> bool {
    if slot.map(|(_, k)| k) == key {
        return true;
    }
    if other.is_some_and(|(_, k)| Some(k) == key) {
        return false;
    }
    let id = if slot.is_some_and(|(id, _)| id == base) {
        base + 1
    } else {
        base
    };
    let next = key.map(|k| (id, k));
    unsafe {
        if let Some(k) = key.filter(|k| !k.uses_raw_input())
            && RegisterHotKey(hwnd, id, MOD_NOREPEAT | k.mods as u32, k.key as u32) == 0
        {
            return false;
        }
        if !raw(other)
            && raw(*slot) != raw(next)
            && !pairs::listen(if raw(next) { hwnd } else { null_mut() })
        {
            if next.is_some() && !raw(next) {
                UnregisterHotKey(hwnd, id);
            }
            return false;
        }
        if let Some((old, k)) = *slot
            && !k.uses_raw_input()
        {
            UnregisterHotKey(hwnd, old);
        }
    }
    *slot = next;
    true
}

impl System for Win {
    fn bind(&mut self, k: Chord) -> bool {
        k.valid() && bind_slot(self.hwnd, &mut self.reg, self.hold_reg, 100, Some(k))
    }
    fn bind_hold(&mut self, k: Option<Chord>) -> bool {
        k.is_none_or(Chord::hold_valid)
            && bind_slot(self.hwnd, &mut self.hold_reg, self.reg, 102, k)
    }
    fn escape(&mut self, on: bool) {
        unsafe {
            if on {
                RegisterHotKey(self.hwnd, 90, MOD_NOREPEAT, VK_ESCAPE as u32);
            } else {
                UnregisterHotKey(self.hwnd, 90);
            }
        }
    }
    fn focus(&self) -> Focus {
        let (w, g) = gui_info();
        if w == self.hwnd || w == self.prefs.hwnd {
            Focus::default()
        } else {
            Focus(w as u64, g.hwndFocus as u64)
        }
    }
    fn modifiers(&self) -> bool {
        [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            .chain(self.reg.map(|(_, chord)| chord.key))
            .chain(self.hold_reg.map(|(_, chord)| chord.key))
            .any(|k| unsafe { GetAsyncKeyState(k as i32) < 0 })
    }
    fn begin(&mut self) -> InputMode {
        let (mode, field) = field::capture();
        self.field = field;
        mode
    }
    fn end(&mut self) {
        self.field = None;
    }
    fn revise(&mut self, old: &str, new: &str) -> Result<(), super::WriteError> {
        let before = self.focus();
        let field = self.field.as_ref().ok_or("Поле изменилось")?;
        if let Some(edit) = field.prepare(old, new)? {
            let items = edit_inputs(edit.backspaces, edit.suffix);
            if self.focus() != before || before.0 == 0 || self.modifiers() {
                return Err("Поле изменилось".into());
            }
            send_inputs(&items)?;
        }
        Ok(())
    }
    fn insert(&mut self, text: &str) -> Result<(), &'static str> {
        if blocked_edit(gui_info().1.hwndFocus) {
            return Err("Поле недоступно для ввода");
        }
        send_inputs(&edit_inputs(0, text))
    }
}

// One SendInput call keeps the verified deletions and the new text together.
// No Shift+Left, clipboard access, or transient visible UIA selection.
fn edit_inputs(backspaces: usize, text: &str) -> Vec<INPUT> {
    let mut items = Vec::with_capacity((backspaces + text.len()) * 2);
    for _ in 0..backspaces {
        for flags in [0, KEYEVENTF_KEYUP] {
            items.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_BACK,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
    }
    items.extend(
        text.encode_utf16()
            .flat_map(|u| [key_input(u, false), key_input(u, true)]),
    );
    items
}

fn send_inputs(items: &[INPUT]) -> Result<(), &'static str> {
    if items.is_empty()
        || unsafe {
            SendInput(
                items.len() as u32,
                items.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        } == items.len() as u32
    {
        Ok(())
    } else {
        Err("Ввод заблокирован Windows")
    }
}
impl Win {
    fn tray(&self, op: u32) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let mut title = String::from("SKVOZA VOICE");
        if let Some((_, key)) = self.reg {
            title.push_str(&format!(" · {}", key.label()));
        }
        if let Some((_, key)) = self.hold_reg {
            title.push_str(&format!(" · Удерживать {}", key.label()));
        }
        let tip = wide(&title);
        data.szTip[..tip.len()].copy_from_slice(&tip);
        unsafe {
            Shell_NotifyIconW(op, &data);
        }
    }
    fn menu(&self, a: &App) -> Option<Action> {
        unsafe {
            fn populate(rows: Vec<Menu>, actions: &mut Vec<Action>) -> HMENU {
                unsafe {
                    let menu = CreatePopupMenu();
                    for entry in rows {
                        match entry {
                            Menu::Rule => {
                                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            }
                            Menu::Item(label, act, on) => {
                                actions.push(act);
                                let flags = if on == Some(true) {
                                    MF_CHECKED
                                } else {
                                    MF_STRING
                                };
                                AppendMenuW(menu, flags, actions.len(), wide(&label).as_ptr());
                            }
                            Menu::Group(label, children) => {
                                let sub = populate(children, actions);
                                AppendMenuW(menu, MF_POPUP, sub as usize, wide(&label).as_ptr());
                            }
                            Menu::Note(label) => {
                                AppendMenuW(menu, MF_GRAYED, 0, wide(&label).as_ptr());
                            }
                        }
                    }
                    menu
                }
            }
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            let mut actions = vec![];
            let m = populate(a.menu(), &mut actions);
            if !a.mode.active() {
                SetForegroundWindow(self.hwnd);
            }
            let k = TrackPopupMenu(
                m,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(m);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            actions.get((k as usize).wrapping_sub(1)).copied()
        }
    }

    fn draw(&mut self, a: &App) -> Result<(), String> {
        unsafe {
            let changed = a.mode != self.old;
            let entering = a.mode == Mode::Opening || self.old == Mode::Hidden;
            self.old = a.mode;
            if a.mode == Mode::Hidden {
                ShowWindow(self.hwnd, SW_HIDE);
                return Ok(());
            }
            if (changed && entering)
                || a.pinned
                    .is_some_and(|(x, y)| x != self.pos.x || y != self.pos.y)
            {
                self.pos = a.pinned.map(|(x, y)| POINT { x, y }).unwrap_or_else(anchor);
                let mon = MonitorFromPoint(self.pos, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(mon, &mut mi);
                self.work = mi.rcWork;
                let (mut x, mut y) = (96, 96);
                GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                self.scale = (x as f32 / 96.).clamp(1., 4.);
            }
            let pix = ui::render(a, self.scale);
            #[cfg(test)]
            if a.mode == Mode::Live
                && a.meter.level > 0.15
                && a.meter.age() > 0.38
                && let Some(path) = std::env::var_os("GOVORI_PREVIEW")
            {
                let path = std::path::PathBuf::from(path).join("windows-strip.png");
                if !path.exists() {
                    let _ = pix.save_png(path);
                }
            }
            let (w, h) = (pix.width() as i32, pix.height() as i32);
            let bounds = self.work;
            let mut dst = if a.pinned.is_some() {
                self.pos
            } else {
                let gap = (18. * self.scale) as i32;
                POINT {
                    x: self.pos.x - w / 2,
                    y: if self.pos.y - h - gap >= bounds.top {
                        self.pos.y - h - gap
                    } else {
                        self.pos.y + gap * 2
                    },
                }
            };
            dst.x = dst.x.min(bounds.right - w - 6).max(bounds.left + 6);
            dst.y = dst.y.min(bounds.bottom - h - 6).max(bounds.top + 6);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return Err("Нет памяти для окна".into());
            }
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), pix.data().len());
            for (p, q) in pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pix.data().as_chunks::<4>().0)
            {
                p.copy_from_slice(&[q[2], q[1], q[0], q[3]]);
            }
            let old = SelectObject(dc, bmp);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &dst,
                &SIZE { cx: w, cy: h },
                dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            if ok == 0 {
                return Err("Не удалось показать микрофон".into());
            }
            if changed {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
            }
        }
        Ok(())
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_CLOSE | WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            WM_ERASEBKGND => 1,
            TRAY => {
                let code = lp as u32;
                if matches!(code, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) {
                    PostMessageW(hwnd, if code == WM_LBUTTONUP { REOPEN } else { MENU }, 0, 0);
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
pub fn run() -> Result<(), String> {
    if duck::worker() {
        return Ok(());
    }
    run_app(|_, _| {})
}

fn run_app(configure: impl FnOnce(&mut App, &mut Win)) -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex = CreateMutexW(
            null(),
            0,
            w!("Local\\SkvozaVoice.LocalDictation.Instance.1"),
        );
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let prev = FindWindowW(WINDOW, null());
            if !prev.is_null() {
                PostMessageW(prev, REOPEN, 0, 0);
            }
            CloseHandle(mutex);
            return Ok(());
        }
        let _com = field::Apartment::new();
        let h = GetModuleHandleW(null());
        // MAKEINTRESOURCEW(1) selects the icon embedded by winresource.
        let icon = LoadImageW(
            h,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: h,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: WINDOW,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            WINDOW,
            w!("SKVOZA VOICE"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            h,
            null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut os = Win {
            prefs: settings::Window::new(h, icon)?,
            hwnd,
            reg: None,
            hold_reg: None,
            scale: 1.,
            pos: POINT::default(),
            work: RECT::default(),
            old: Mode::Hidden,
            field: None,
            icon,
        };
        let mut a = App::new(&mut os);
        configure(&mut a, &mut os);
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        os.tray(NIM_ADD);
        let mut msg = MSG::default();
        let mut timer = 0;
        let mut poll_drag = false;
        let mut pair = pairs::Press::default();
        let mut held = hold::Gesture::default();
        let mut duck = duck::Duck::default();
        loop {
            if !duck.sync(a.duck && matches!(a.mode, Mode::Opening | Mode::Live)) {
                a.status = "Не удалось приглушить звук".into();
            }
            a.tick(&mut os);
            if !matches!(a.mode, Mode::Opening | Mode::Live) {
                duck.sync(false);
            }
            if a.drag.is_none() && GetCapture() == hwnd {
                ReleaseCapture();
            }
            if a.quit {
                break;
            }
            if a.dirty {
                os.prefs.sync(&mut a);
                os.draw(&a)?;
                a.dirty = false;
            }
            let interval = if a.mode.active() || held.pending() {
                16
            } else if a.fetching.is_some() || a.expires.is_some() {
                80
            } else if !a.last_text.is_empty() {
                1000
            } else {
                0
            };
            if timer != interval {
                if timer != 0 {
                    KillTimer(hwnd, 1);
                }
                timer = interval;
                if timer != 0 {
                    SetTimer(hwnd, 1, timer, None);
                }
            }
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            let mut command = None;
            let px = msg.lParam as i16 as i32;
            let py = (msg.lParam >> 16) as i16 as i32;
            let (x, y) = (px as f32 / os.scale, py as f32 / os.scale);
            match msg.message {
                WM_INPUT if msg.hwnd == hwnd => {
                    // Raw input is enabled only for modifier-only shortcuts.
                    // Always give Windows its foreground input cleanup pass.
                    if !a.prefs.capturing() {
                        let released = pair.raw(msg.lParam);
                        if let Some((_, key)) = os.hold_reg.filter(|(_, k)| k.uses_raw_input()) {
                            held.observe_modifiers(
                                pair.down() == Some(key),
                                a.mode,
                                std::time::Instant::now(),
                            );
                        }
                        if os.reg.is_some_and(|(_, key)| released == Some(key)) {
                            command = Some(Action::Toggle);
                        }
                    }
                    DefWindowProcW(hwnd, WM_INPUT, msg.wParam, msg.lParam);
                }
                _ if msg.hwnd == os.prefs.hwnd => {
                    command = os.prefs.event(&mut a, &msg);
                }
                WM_HOTKEY if msg.hwnd == hwnd => {
                    let matches_id =
                        |(id, k): (i32, Chord)| !k.uses_raw_input() && msg.wParam == id as usize;
                    if msg.wParam == 90 {
                        command = Some(Action::Cancel);
                    } else if let Some((_, key)) = os
                        .reg
                        .into_iter()
                        .chain(os.hold_reg)
                        .find(|&r| matches_id(r))
                    {
                        command = if a.prefs.capturing() {
                            super::preferences::input(
                                &mut a,
                                super::preferences::Input::Keys(key),
                                0.,
                                0.,
                            )
                        } else if os.hold_reg.is_some_and(matches_id) {
                            held.start(a.mode)
                        } else {
                            Some(Action::Toggle)
                        };
                    }
                }
                WM_LBUTTONDOWN if msg.hwnd == hwnd => {
                    let mut origin = POINT::default();
                    ClientToScreen(hwnd, &mut origin);
                    a.press(
                        (origin.x, origin.y),
                        (origin.x + px, origin.y + py),
                        x,
                        y,
                        os.scale,
                    );
                    if a.drag.is_some() {
                        poll_drag = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
                        SetCapture(hwnd);
                    }
                }
                WM_LBUTTONUP if msg.hwnd == hwnd => {
                    // Physical mouse messages include desktop coordinates valid at dispatch.
                    // Converting an old client position after moving the strip causes drift.
                    let mut p = msg.pt;
                    if !poll_drag {
                        p = POINT { x: px, y: py };
                        ClientToScreen(hwnd, &mut p);
                    }
                    a.motion((p.x, p.y));
                    command = a.release(x, y);
                    if GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                }
                WM_CANCELMODE if msg.hwnd == hwnd => {
                    a.drag = None;
                }
                WM_TIMER if msg.hwnd == hwnd && a.drag.is_some() => {
                    // A NOACTIVATE window can lose mouse messages outside its bounds.
                    // Follow a real drag without making the recording strip the foreground window.
                    if poll_drag {
                        let mut p = POINT::default();
                        if GetCursorPos(&mut p) != 0 {
                            a.motion((p.x, p.y));
                            if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                                ScreenToClient(hwnd, &mut p);
                                command = a.release(p.x as f32 / os.scale, p.y as f32 / os.scale);
                            }
                        }
                    }
                }
                WM_RBUTTONDOWN if msg.hwnd == hwnd => command = Some(Action::Cancel),
                WM_MOUSEMOVE if msg.hwnd == hwnd => {
                    if a.drag.is_some() {
                        let mut p = msg.pt;
                        if !poll_drag {
                            p = POINT { x: px, y: py };
                            ClientToScreen(hwnd, &mut p);
                        }
                        a.motion((p.x, p.y));
                    }
                    a.point(x, y);
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if a.drag.is_some() || (a.mode.active() && a.hover.is_none()) {
                            IDC_SIZEALL
                        } else if a.hover.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ));
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut track);
                }
                0x02a3 => a.point(-1., -1.),
                REOPEN if !a.mode.active() => command = Some(Action::Settings),
                REOPEN | MENU => command = os.menu(&a),
                id if id == taskbar => os.tray(NIM_ADD),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if command.is_none()
                && held.tracking()
                && let Some((_, key)) = os.hold_reg
            {
                // RegisterHotKey(Esc) alone does not fire while Ctrl/Alt is down.
                if GetAsyncKeyState(VK_ESCAPE as i32) < 0 && a.mode.active() {
                    command = Some(Action::Cancel);
                } else {
                    command = held.poll(a.mode, hold::down(key), std::time::Instant::now());
                }
            }
            if let Some(act) = command {
                if act == Action::BeginHold {
                    // Once a hold wins, adding Ctrl and releasing cannot fire the toggle too.
                    pair.cancel();
                }
                if matches!(act, Action::Toggle | Action::BeginHold) && a.prefs.open {
                    a.prefs.close();
                    os.prefs.sync(&mut a);
                }
                a.act(act, &mut os);
                if matches!(act, Action::Key(_) | Action::HoldKey(_)) {
                    os.tray(NIM_MODIFY);
                }
            }
            if a.prefs.capturing()
                || matches!(
                    command,
                    Some(Action::Key(_) | Action::HoldKey(_) | Action::Cancel | Action::Quit)
                )
            {
                pair = pairs::Press::default();
                held = hold::Gesture::default();
            }
        }
        if raw(os.reg) || raw(os.hold_reg) {
            pairs::listen(null_mut());
        }
        os.tray(NIM_DELETE);
        DestroyWindow(hwnd);
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        Ok(())
    }
}
