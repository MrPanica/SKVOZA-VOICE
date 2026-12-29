//! Interactive test with an isolated native edit field. The test binary uses a WAV in place of a mic.
use super::*;
use std::time::{Duration, Instant};

mod chromium;

#[test]
fn protected_native_fields_are_blocked() {
    unsafe {
        for style in [0, ES_PASSWORD, ES_READONLY] {
            let hwnd = CreateWindowExW(
                0,
                w!("EDIT"),
                w!(""),
                WS_POPUP | style as u32,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            let blocked = blocked_edit(hwnd);
            DestroyWindow(hwnd);
            assert_eq!(blocked, style != 0);
        }
    }
}

#[test]
fn correction_is_one_ordered_batch_of_key_pairs() {
    let items = edit_inputs(2, "Я!");
    let keys: Vec<_> = items
        .iter()
        .map(|event| {
            assert_eq!(event.r#type, INPUT_KEYBOARD);
            let key = unsafe { event.Anonymous.ki };
            (key.wVk, key.wScan, key.dwFlags)
        })
        .collect();
    let up = KEYEVENTF_KEYUP;
    let unicode = KEYEVENTF_UNICODE;
    assert_eq!(
        keys,
        [
            (VK_BACK, 0, 0),
            (VK_BACK, 0, up),
            (VK_BACK, 0, 0),
            (VK_BACK, 0, up),
            (0, 'Я' as u16, unicode),
            (0, 'Я' as u16, unicode | up),
            (0, '!' as u16, unicode),
            (0, '!' as u16, unicode | up),
        ]
    );
    assert!(edit_inputs(0, "").is_empty());
    assert_eq!(edit_inputs(3, "").len(), 6);
    assert_eq!(edit_inputs(0, "🦔").len(), 4);
}

fn wait_until(timeout: u64, mut ok: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    unsafe {
        while start.elapsed() < Duration::from_millis(timeout) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    false
}
unsafe fn click_target(target: HWND, point: POINT) {
    unsafe {
        let mut old = POINT::default();
        assert_ne!(GetCursorPos(&mut old), 0);
        assert_eq!(WindowFromPoint(point), target);
        assert_ne!(SetCursorPos(point.x, point.y), 0);
        let mut actual = POINT::default();
        let pressed = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        });
        if GetCursorPos(&mut actual) != 0
            && actual.x == point.x
            && actual.y == point.y
            && WindowFromPoint(actual) == target
        {
            SendInput(2, pressed.as_ptr(), size_of::<INPUT>() as i32);
            wait_until(150, || GetForegroundWindow() == target);
        }
        if GetCursorPos(&mut actual) != 0 && actual.x == point.x && actual.y == point.y {
            SetCursorPos(old.x, old.y);
        }
    }
}
unsafe fn chord(target: HWND, keys: &[u16]) {
    unsafe {
        assert_eq!(
            GetForegroundWindow(),
            target,
            "Skipping synthetic input outside the test window"
        );
        assert_eq!(GetFocus(), target);
        let mut events = vec![];
        for (vk, up) in keys
            .iter()
            .map(|k| (*k, false))
            .chain(keys.iter().rev().map(|k| (*k, true)))
        {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                        ..Default::default()
                    },
                },
            });
        }
        assert_eq!(
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                size_of::<INPUT>() as i32
            ),
            events.len() as u32
        );
    }
}
#[test]
#[ignore = "interactive: check capture and raw input using two test-owned windows"]
fn capture_and_trigger_ctrl_left_alt() {
    use crate::desktop::{
        preferences::{self, Input},
        shortcut::CTRL,
        tests::Mock,
    };
    let expected = Chord {
        mods: CTRL,
        key: VK_LMENU,
    };
    let mut a = App::new(&mut Mock::default());
    a.act(Action::Settings, &mut Mock::default());
    unsafe {
        let prior = GetForegroundWindow();
        let module = GetModuleHandleW(null());
        let mut prefs = settings::Window::new(module, null_mut()).unwrap();
        prefs.sync(&mut a);
        if !wait_until(240, || GetForegroundWindow() == prefs.hwnd)
            && std::env::var("GOVORI_TEST_CLICK").as_deref() == Ok("1")
        {
            SetWindowPos(
                prefs.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let mut point = POINT { x: 14, y: 170 };
            ClientToScreen(prefs.hwnd, &mut point);
            click_target(prefs.hwnd, point);
        }
        SetFocus(prefs.hwnd);
        assert!(wait_until(1400, || GetForegroundWindow() == prefs.hwnd
            && GetFocus() == prefs.hwnd));
        let alt = Chord {
            mods: 0,
            key: VK_LMENU,
        };
        for (y, keys, wanted) in [
            (282., &[VK_LCONTROL, VK_LMENU][..], Action::Key(expected)),
            (337., &[VK_LMENU][..], Action::HoldKey(Some(alt))),
        ] {
            preferences::input(&mut a, Input::Down, 230., y);
            preferences::input(&mut a, Input::Up, 230., y);
            assert!(a.prefs.capturing());
            chord(prefs.hwnd, keys);
            let start = Instant::now();
            let mut action = None;
            while action.is_none() && start.elapsed() < Duration::from_secs(2) {
                let mut m = MSG::default();
                if PeekMessageW(&mut m, prefs.hwnd, 0, 0, PM_REMOVE) != 0 {
                    action = prefs.event(&mut a, &m);
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            assert_eq!(action, Some(wanted));
            a.act(wanted, &mut Mock::default());
            prefs.sync(&mut a);
        }
        assert_eq!(a.key, expected);
        assert_eq!(a.hold_key, Some(alt));
        if let Some(dir) = std::env::var_os("GOVORI_PREVIEW") {
            preferences::render(&a, 1.)
                .save_png(std::path::PathBuf::from(dir).join("ctrl-left-alt.png"))
                .unwrap();
        }
        assert!(pairs::listen(prefs.hwnd));
        let target = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("EDIT"),
            w!(""),
            WS_POPUP | WS_BORDER | WS_VISIBLE,
            80,
            120,
            400,
            40,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        assert!(!target.is_null());
        SetForegroundWindow(target);
        SetFocus(target);
        assert!(wait_until(1200, || GetForegroundWindow() == target
            && GetFocus() == target));
        let mut p = pairs::Press::default();
        let mut received = Vec::new();
        for keys in [[VK_LCONTROL, VK_LMENU], [VK_LMENU, VK_LCONTROL]] {
            chord(target, &keys);
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(350) {
                let mut m = MSG::default();
                if PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                } else {
                    if m.hwnd == prefs.hwnd
                        && m.message == WM_INPUT
                        && let Some(key) = p.raw(m.lParam)
                    {
                        received.push(key);
                    }
                    DispatchMessageW(&m);
                }
            }
        }
        assert!(pairs::listen(null_mut()));
        DestroyWindow(target);
        if !prior.is_null() {
            SetForegroundWindow(prior);
        }
        assert_eq!(received, [expected, expected]);
    }
}

#[test]
#[ignore = "interactive: set GOVORI_TEST_WAV and SKVOZA_EXPECTED for a short English PCM16 clip"]
fn hold_to_dictate() {
    let expected = std::env::var("SKVOZA_EXPECTED").unwrap();
    assert!(std::env::var_os("GOVORI_TEST_WAV").is_some());
    unsafe {
        assert!(
            FindWindowW(WINDOW, null()).is_null(),
            "Exit the existing instance first"
        );
        let prior = GetForegroundWindow();
        let handle = std::thread::spawn(|| {
            run_app(|a, os| {
                a.act(Action::Language(1), os);
                a.act(
                    Action::Key(Chord {
                        mods: 2,
                        key: VK_LMENU,
                    }),
                    os,
                );
                let alt = Chord {
                    mods: 0,
                    key: VK_LMENU,
                };
                // Switch between RegisterHotKey and raw input without dropping
                // the shared subscription that still serves Ctrl + Left Alt.
                let f_key = Chord {
                    mods: 0,
                    key: VK_F23,
                };
                for choice in [Some(alt), Some(f_key), None, Some(alt)] {
                    a.act(Action::HoldKey(choice), os);
                    assert_eq!(os.hold_reg.map(|(_, k)| k), choice);
                    assert_eq!(a.hold_key, choice);
                    assert_eq!(os.reg.map(|(_, k)| k), Some(a.key));
                }
                assert!(a.bound && a.key.key == VK_LMENU);
            })
        });
        assert!(wait_until(4000, || !FindWindowW(WINDOW, null()).is_null()));
        let panel = FindWindowW(WINDOW, null());
        wait_until(300, || false);
        let target = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("EDIT"),
            w!(""),
            WS_POPUP | WS_BORDER | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            75,
            120,
            670,
            52,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!target.is_null());
        SetForegroundWindow(target);
        SetFocus(target);
        if !wait_until(220, || {
            GetForegroundWindow() == target && GetFocus() == target
        }) && std::env::var("GOVORI_TEST_CLICK").as_deref() == Ok("1")
        {
            click_target(target, POINT { x: 120, y: 140 });
        }
        assert!(wait_until(1200, || GetForegroundWindow() == target
            && GetFocus() == target));
        let hot = [VK_LMENU];
        chord(target, &hot);
        assert!(
            !wait_until(350, || IsWindowVisible(panel) != 0),
            "tap started capture"
        );
        let keys = |up: bool| {
            let mut k = hot;
            if up {
                k.reverse();
            }
            let batch = k.map(|key| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                        ..Default::default()
                    },
                },
            });
            SendInput(
                batch.len() as u32,
                batch.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        assert_eq!(GetForegroundWindow(), target);
        assert_eq!(GetFocus(), target);
        let pressed = keys(false);
        let started = wait_until(1800, || IsWindowVisible(panel) != 0);
        wait_until(620, || false);
        let steady = IsWindowVisible(panel) != 0 && GetWindowTextLengthW(target) == 0;
        let released = keys(true);
        assert_eq!((pressed, released), (1, 1));
        assert!(started && steady, "did not stay in hold mode");
        assert!(wait_until(5000, || IsWindowVisible(panel) == 0
            && GetWindowTextLengthW(target)
                == expected.encode_utf16().count() as i32));
        let mut buf = [0; 512];
        let n = GetWindowTextW(target, buf.as_mut_ptr(), 512);
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), expected);

        // Start Alt-first, then stop Ctrl-first. The single Alt must not win.
        SetWindowTextW(target, w!(""));
        chord(target, &[VK_LMENU, VK_LCONTROL]);
        assert!(wait_until(1800, || IsWindowVisible(panel) != 0));
        wait_until(620, || false);
        assert_ne!(IsWindowVisible(panel), 0);
        chord(target, &[VK_LCONTROL, VK_LMENU]);
        assert!(wait_until(5000, || IsWindowVisible(panel) == 0
            && GetWindowTextLengthW(target)
                == expected.encode_utf16().count() as i32));
        let n = GetWindowTextW(target, buf.as_mut_ptr(), 512);
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), expected);
        PostMessageW(panel, WM_CLOSE, 0, 0);
        DestroyWindow(target);
        if !prior.is_null() {
            SetForegroundWindow(prior);
        }
        handle.join().unwrap().unwrap();
    }
}

#[test]
#[ignore = "interactive, set GOVORI_TEST_WAV to Russian PCM16 WAV"]
fn type_in_native_edit() {
    exercise(false);
}
#[test]
#[ignore = "interactive UI Automation test with a RichEdit control"]
fn type_in_rich_edit() {
    exercise(true);
}
fn exercise(rich: bool) {
    use cpal::traits::{DeviceTrait, HostTrait};
    assert!(std::env::var("GOVORI_TEST_WAV").is_ok());
    if let Some(input) = cpal::default_host().default_input_device() {
        println!("Default input config: {:?}", input.default_input_config());
    }
    unsafe {
        assert!(
            FindWindowW(WINDOW, null()).is_null(),
            "Exit the existing instance first"
        );
        let prior = GetForegroundWindow();
        let handle = std::thread::spawn(run);
        assert!(wait_until(4000, || !FindWindowW(WINDOW, null()).is_null()));
        let panel = FindWindowW(WINDOW, null());
        wait_until(120, || false);
        assert_eq!(IsWindowVisible(panel), 0, "startup must be tray-only");
        if rich {
            assert!(
                !windows_sys::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll"))
                    .is_null()
            );
        }
        // Bind a chord via the real preferences before starting the RichEdit run.
        // This exercises the modifiers in the window message queue, not a direct App action.
        let hot = if rich {
            [VK_CONTROL, VK_SHIFT, VK_F7]
        } else {
            [VK_CONTROL, VK_SHIFT, VK_SPACE]
        };
        if rich {
            PostMessageW(panel, REOPEN, 0, 0);
            let settings = FindWindowW(settings::CLASS, null());
            assert!(wait_until(1400, || IsWindowVisible(settings) != 0
                && GetForegroundWindow() == settings));
            let dpi = GetDpiForWindow(settings) as i32;
            let position = ((280 * dpi / 96) << 16 | (320 * dpi / 96)) as isize;
            PostMessageW(settings, WM_LBUTTONDOWN, 1, position);
            PostMessageW(settings, WM_LBUTTONUP, 0, position);
            wait_until(130, || false);
            assert_eq!(GetForegroundWindow(), settings);
            let mut keys = vec![];
            for (key, up) in hot
                .iter()
                .map(|k| (*k, false))
                .chain(hot.iter().rev().map(|k| (*k, true)))
            {
                keys.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: key,
                            dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                            ..Default::default()
                        },
                    },
                });
            }
            assert_eq!(
                SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32),
                keys.len() as u32
            );
            wait_until(130, || false);
            PostMessageW(settings, WM_CLOSE, 0, 0);
            assert!(wait_until(1500, || IsWindowVisible(settings) == 0));
            println!("Captured Ctrl+Shift+F7");
        }
        let target = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            if rich { w!("RICHEDIT50W") } else { w!("EDIT") },
            w!(""),
            WS_POPUP | WS_BORDER | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            75,
            120,
            670,
            52,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!target.is_null());
        SetForegroundWindow(target);
        SetFocus(target);
        // Windows sometimes leaves focus with the previous app. Only the optional
        // interactive harness may click, and only inside the verified test HWND.
        if !wait_until(200, || {
            GetForegroundWindow() == target && GetFocus() == target
        }) && std::env::var("GOVORI_TEST_CLICK").as_deref() == Ok("1")
        {
            click_target(target, POINT { x: 120, y: 140 });
        }
        assert!(wait_until(2000, || GetForegroundWindow() == target
            && GetFocus() == target));

        let hud = || {
            let mut rect = RECT::default();
            GetWindowRect(panel, &mut rect);
            rect.bottom - rect.top
        };
        let full = (GetDpiForWindow(target) as f32 * 40. / 96.).round() as i32;
        let read = || {
            let mut b = [0; 512];
            let n = GetWindowTextW(target, b.as_mut_ptr(), 512);
            String::from_utf16_lossy(&b[..n as usize])
        };
        let prefix = "до [";
        let initial = wide("до [] после");
        SetWindowTextW(target, initial.as_ptr());
        let start = prefix.encode_utf16().count();
        SendMessageW(
            target,
            windows_sys::Win32::UI::Controls::EM_SETSEL,
            start,
            start as isize,
        );
        chord(target, &hot);
        assert!(
            wait_until(2000, || (hud() - full).abs() <= 1
                && IsWindowVisible(panel) != 0),
            "did not receive hotkey"
        );
        assert!(
            wait_until(3000, || read().contains("Привет")),
            "no live words, got {:?}",
            read()
        );
        println!("Before stop, {} px HUD, field {:?}", hud(), read());
        let rect = || {
            let mut b = RECT::default();
            GetWindowRect(panel, &mut b);
            b
        };
        let before = rect();
        let coords = |x: i32, y: i32| ((y << 16) | (x & 65535)) as isize;
        PostMessageW(panel, WM_LBUTTONDOWN, 1, coords(12, 21));
        PostMessageW(panel, WM_MOUSEMOVE, 1, coords(207, 194));
        assert!(
            wait_until(500, || rect().left == before.left + 195
                && rect().top == before.top + 173),
            "drag did not move the strip"
        );
        PostMessageW(panel, WM_LBUTTONUP, 0, coords(12, 21));
        wait_until(550, || false);
        assert!(IsWindowVisible(panel) != 0 && rect().left == before.left + 195);
        assert_eq!(GetFocus(), target);
        // Exercise the non-activating window with an actual pointer gesture as well.
        // Never press outside the test strip. Restore the pointer if still at our endpoint.
        if !rich && std::env::var("GOVORI_TEST_CLICK").as_deref() == Ok("1") {
            let at = rect();
            let from = POINT {
                x: at.left + 12,
                y: at.top + 18,
            };
            let to = POINT {
                x: from.x + 112,
                y: from.y + 86,
            };
            let mut original = POINT::default();
            assert_ne!(GetCursorPos(&mut original), 0);
            let button = |flags| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            assert_eq!(WindowFromPoint(from), panel);
            assert_ne!(SetCursorPos(from.x, from.y), 0);
            wait_until(30, || false);
            let mut current = POINT::default();
            assert_ne!(GetCursorPos(&mut current), 0);
            assert_eq!(WindowFromPoint(current), panel);
            assert_eq!(GetForegroundWindow(), target);
            assert_eq!(
                SendInput(1, &button(MOUSEEVENTF_LEFTDOWN), size_of::<INPUT>() as i32),
                1
            );
            wait_until(70, || false);
            SetCursorPos(to.x, to.y);
            wait_until(130, || false);
            SendInput(1, &button(MOUSEEVENTF_LEFTUP), size_of::<INPUT>() as i32);
            wait_until(100, || false);
            if GetCursorPos(&mut current) != 0 && current.x == to.x && current.y == to.y {
                SetCursorPos(original.x, original.y);
            }
            assert_eq!((rect().left, rect().top), (at.left + 112, at.top + 86));
            assert_eq!(GetForegroundWindow(), target);
            assert_eq!(GetFocus(), target);
            println!("Pointer drag beyond strip passed");
        }
        let pinned = rect();
        println!("Moved by 195,173. Field retained keyboard focus.");
        assert_eq!(GetForegroundWindow(), target);
        chord(target, &hot);
        assert!(
            wait_until(5000, || IsWindowVisible(panel) == 0
                && GetWindowTextLengthW(target) > 45),
            "no transcript"
        );
        wait_until(250, || false);
        let mut buf = [0; 512];
        let n = GetWindowTextW(target, buf.as_mut_ptr(), 512);
        let text = String::from_utf16_lossy(&buf[..n as usize]);
        println!("Native Edit received {text:?}");
        assert_eq!(
            text,
            "до [Привет! Это проверка голосового ввода. Сегодня хорошая погода.] после"
        );
        assert!(!text.contains(['\n', '\r']));
        chord(target, &hot);
        assert!(
            wait_until(3000, || GetWindowTextLengthW(target) > n),
            "No live text for Esc"
        );
        assert_eq!(
            (rect().left, rect().top),
            (pinned.left, pinned.top),
            "dragged position must survive another dictation"
        );
        println!("Reopened at the pinned location.");
        chord(target, &[VK_ESCAPE]);
        assert!(wait_until(1500, || IsWindowVisible(panel) == 0));
        assert_eq!(read(), text, "Esc must restore adjacent text");
        chord(target, &hot);
        assert!(wait_until(3000, || GetWindowTextLengthW(target) > n));
        let own = wide("Текст изменён вручную");
        SetWindowTextW(target, own.as_ptr());
        chord(target, &[VK_ESCAPE]);
        assert!(wait_until(1500, || IsWindowVisible(panel) == 0));
        assert_eq!(read(), "Текст изменён вручную");
        PostMessageW(panel, WM_CLOSE, 0, 0);
        DestroyWindow(target);
        if !prior.is_null() {
            SetForegroundWindow(prior);
        }
        handle.join().unwrap().unwrap();
    }
}
