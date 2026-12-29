//! An ordinary focusable HWND, independent from the no-activate microphone.
//! The system still owns moving, DPI transitions, the shadow and Alt+F4.
use super::super::preferences::{self as prefs, Input};
use super::*;
use windows_sys::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};

pub(super) const CLASS: *const u16 = w!("SkvozaVoice.LocalDictation.Settings.1");
const HIDE: u32 = WM_APP + 43;
const RESCALE: u32 = WM_APP + 44;

struct Frame {
    pixels: Vec<u8>,
    width: i32,
    height: i32,
    scale: f32,
}
impl Frame {
    fn new(a: &App, s: f32) -> Self {
        let pix = prefs::render(a, s);
        let (width, height) = (pix.width() as i32, pix.height() as i32);
        let mut pixels = pix.take();
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        Self {
            width,
            height,
            scale: s,
            pixels,
        }
    }
    unsafe fn paint(&self, dc: HDC) {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: self.width,
                    biHeight: -self.height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            SetDIBitsToDevice(
                dc,
                0,
                0,
                self.width as u32,
                self.height as u32,
                0,
                0,
                0,
                self.height as u32,
                self.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let frame = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Frame;
        match msg {
            WM_NCCALCSIZE => 0,
            WM_ERASEBKGND => 1,
            WM_NCHITTEST if !frame.is_null() => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                let s = (*frame).scale;
                if prefs::draggable(pt.x as f32 / s, pt.y as f32 / s) {
                    HTCAPTION as isize
                } else {
                    HTCLIENT as isize
                }
            }
            WM_NCLBUTTONDBLCLK => 0,
            WM_SYSCOMMAND if (wp as u32 & 0xfff0) == SC_MINIMIZE => {
                PostMessageW(hwnd, HIDE, 0, 0);
                0
            }
            WM_CLOSE => {
                PostMessageW(hwnd, HIDE, 0, 0);
                0
            }
            WM_DPICHANGED => {
                let suggested = *(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                PostMessageW(hwnd, RESCALE, 0, 0);
                0
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                if let Some(f) = frame.as_ref() {
                    f.paint(dc);
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_PRINT | WM_PRINTCLIENT => {
                if let Some(f) = frame.as_ref() {
                    f.paint(wp as HDC);
                }
                0
            }
            WM_NCDESTROY => {
                let old = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut Frame;
                if !old.is_null() {
                    drop(Box::from_raw(old));
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub(super) struct Window {
    pub hwnd: HWND,
    pair: pairs::Press,
    scale: f32,
    shown: bool,
    last_size: (i32, i32),
}

impl Window {
    pub fn new(module: HINSTANCE, icon: HICON) -> Result<Self, String> {
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                hIcon: icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("SKVOZA VOICE — Настройки диктовки"),
                WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner).cast(),
                size_of::<i32>() as u32,
            );
            DwmExtendFrameIntoClientArea(
                hwnd,
                &MARGINS {
                    cxLeftWidth: 1,
                    cxRightWidth: 1,
                    cyTopHeight: 1,
                    cyBottomHeight: 1,
                },
            );
            Ok(Self {
                hwnd,
                pair: pairs::Press::default(),
                scale: 1.,
                shown: false,
                last_size: (0, 0),
            })
        }
    }
    pub fn sync(&mut self, a: &mut App) {
        if !a.prefs.capturing() {
            self.pair = pairs::Press::default();
        }
        unsafe {
            if !a.prefs.open {
                if self.shown {
                    ShowWindow(self.hwnd, SW_HIDE);
                    self.shown = false;
                    let old = SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) as *mut Frame;
                    if !old.is_null() {
                        drop(Box::from_raw(old));
                    }
                }
                return;
            }
            let mut r = RECT::default();
            let mon = if self.shown {
                GetWindowRect(self.hwnd, &mut r);
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)
            } else {
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
            };
            let mut m = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(mon, &mut m);
            let b = m.rcWork;
            let (mut dx, mut dy) = (96, 96);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.scale = (dx as f32 / 96.)
                .clamp(1., 4.)
                .min((b.right - b.left - 12) as f32 / prefs::WIDTH as f32)
                .min((b.bottom - b.top - 12) as f32 / (prefs::height(a) as f32))
                .max(0.65);
            let frame = Box::new(Frame::new(a, self.scale));
            let (w, h) = (frame.width, frame.height);
            let old = SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, Box::into_raw(frame) as isize)
                as *mut Frame;
            if !old.is_null() {
                drop(Box::from_raw(old));
            }
            if !self.shown || self.last_size != (w, h) {
                let x = if self.shown {
                    r.left
                } else {
                    (b.left + b.right - w) / 2
                };
                let y = if self.shown {
                    r.top
                } else {
                    (b.top + b.bottom - h) / 2
                };
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    x.min(b.right - w).max(b.left),
                    y.min(b.bottom - h).max(b.top),
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                self.last_size = (w, h);
            }
            if !self.shown || a.prefs.raise {
                // A tray starter may pass STARTF_USESHOWWINDOW with SW_HIDE.
                // An explicit tray click must show this first real window.
                SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
                SetForegroundWindow(self.hwnd);
                SetFocus(self.hwnd);
                self.shown = true;
                a.prefs.raise = false;
            }
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
    }
    pub fn event(&mut self, a: &mut App, m: &MSG) -> Option<Action> {
        unsafe {
            if matches!(m.message, WM_KILLFOCUS | WM_CANCELMODE) {
                self.pair = pairs::Press::default();
            }
            if a.prefs.capturing()
                && matches!(
                    m.message,
                    WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
                )
            {
                let up = matches!(m.message, WM_KEYUP | WM_SYSKEYUP);
                let extended = m.lParam & (1 << 24) != 0;
                let scan = ((m.lParam >> 16) & 0xff) as u16;
                if let Some(chord) = self.pair.update(m.wParam as u16, scan, extended, up) {
                    return prefs::input(a, Input::Keys(chord), 0., 0.);
                }
                if up {
                    return None;
                }
            }
            let x = (m.lParam as i16) as f32 / self.scale;
            let y = ((m.lParam >> 16) as i16) as f32 / self.scale;
            let event = match m.message {
                HIDE => return Some(Action::Dismiss),
                RESCALE => {
                    a.dirty = true;
                    return None;
                }
                WM_LBUTTONDOWN => {
                    SetCapture(self.hwnd);
                    Input::Down
                }
                WM_LBUTTONUP => {
                    if GetCapture() == self.hwnd {
                        ReleaseCapture();
                    }
                    Input::Up
                }
                WM_MOUSEMOVE => {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut track);
                    Input::Move
                }
                0x02a3 => Input::Leave,
                WM_CANCELMODE | WM_KILLFOCUS => Input::CancelPress,
                WM_MOUSEWHEEL => {
                    if (m.wParam >> 16) as i16 > 0 {
                        Input::WheelUp
                    } else {
                        Input::WheelDown
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if m.lParam & (1 << 30) == 0 => {
                    let down = |k: u16| GetKeyState(k as i32) < 0;
                    let mods = (down(VK_MENU) as u8)
                        | ((down(VK_CONTROL) as u8) << 1)
                        | ((down(VK_SHIFT) as u8) << 2)
                        | (((down(VK_LWIN) || down(VK_RWIN)) as u8) << 3);
                    let key = m.wParam as u16;
                    if matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) {
                        return None;
                    }
                    if key == VK_F4 && down(VK_MENU) {
                        return Some(Action::Dismiss);
                    }
                    Input::Keys(Chord { key, mods })
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => return None,
                _ => {
                    TranslateMessage(m);
                    DispatchMessageW(m);
                    return None;
                }
            };
            let result = prefs::input(a, event, x, y);
            if event == Input::Move {
                SetCursor(LoadCursorW(
                    null_mut(),
                    if a.prefs.pointer() {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    },
                ));
            }
            result
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
