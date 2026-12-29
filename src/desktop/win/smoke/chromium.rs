//! Opt-in interactive regression test. Use a disposable Chromium profile and
//! send input only to the fixture window belonging to the process we launched.
use super::*;
use std::{fs, path::PathBuf, process::Command};

struct Fixture {
    hwnd: HWND,
    process: std::process::Child,
    dir: PathBuf,
    marker: String,
}

impl Fixture {
    fn title(&self) -> String {
        unsafe {
            let mut title = [0; 512];
            let n = GetWindowTextW(self.hwnd, title.as_mut_ptr(), title.len() as i32);
            String::from_utf16_lossy(&title[..n as usize])
        }
    }

    fn owns(&self, hwnd: HWND) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid == self.process.id()
    }

    fn open(kind: &str) -> Self {
        let browser = std::env::var_os("SKVOZA_TEST_CHROMIUM").expect("path to chrome.exe");
        let marker = format!("skvoza-{}-{kind}", std::process::id());
        let dir = std::env::temp_dir().join(&marker);
        fs::create_dir(&dir).unwrap();
        let html = dir.join("test.html");
        let page = include_str!("editor.html")
            .replace("TEST_MARKER", &marker)
            .replace("TEST_KIND", kind);
        fs::write(&html, page).unwrap();
        let process = Command::new(browser)
            .arg(format!("--user-data-dir={}", dir.join("profile").display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-gpu",
                "--force-renderer-accessibility",
                "--window-size=620,300",
            ])
            .arg(format!(
                "--app=file:///{}",
                html.to_str().unwrap().replace('\\', "/")
            ))
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut f = Self {
            hwnd: null_mut(),
            process,
            dir,
            marker,
        };
        let heading = wide(&format!("{} 0 до [] после", f.marker));
        let ok = wait_until(6000, || unsafe {
            let w = FindWindowW(null(), heading.as_ptr());
            if !f.owns(w) {
                return false;
            }
            f.hwnd = w;
            SetForegroundWindow(w);
            true
        });
        assert!(ok, "Test page failed to load");
        if !wait_until(240, || unsafe { GetForegroundWindow() == f.hwnd })
            && std::env::var("GOVORI_TEST_CLICK").as_deref() == Ok("1")
        {
            // Only click a test-owned window, never a browser or another editor.
            unsafe {
                let helper = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    w!("EDIT"),
                    w!("SKVOZA VOICE test"),
                    WS_POPUP | WS_BORDER | WS_VISIBLE,
                    75,
                    120,
                    330,
                    52,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                assert!(!helper.is_null());
                wait_until(110, || false);
                if GetForegroundWindow() != helper {
                    click_target(helper, POINT { x: 120, y: 140 });
                }
                assert!(f.owns(f.hwnd));
                assert_eq!(GetForegroundWindow(), helper);
                SetForegroundWindow(f.hwnd);
                wait_until(900, || GetForegroundWindow() == f.hwnd);
                DestroyWindow(helper);
            }
        }
        wait_until(220, || false);
        f
    }

    fn check(&self) {
        assert!(
            self.owns(self.hwnd)
                && unsafe { GetForegroundWindow() } == self.hwnd
                && self.title().starts_with(&self.marker),
            "Lost the isolated test window"
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.owns(self.hwnd) {
            unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            }
        }
        if wait_until(2000, || self.process.try_wait().ok().flatten().is_some()) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[test]
#[ignore = "interactive, set SKVOZA_TEST_CHROMIUM to the Chromium executable"]
fn live_revisions() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _com = field::Apartment::new();
    let mut os = Win {
        prefs: settings::Window::new(unsafe { GetModuleHandleW(null()) }, null_mut()).unwrap(),
        hwnd: null_mut(),
        reg: None,
        hold_reg: None,
        scale: 1.,
        pos: POINT::default(),
        work: RECT::default(),
        old: Mode::Hidden,
        field: None,
        icon: null_mut(),
    };
    for kind in ["contenteditable", "textarea"] {
        let page = Fixture::open(kind);
        page.check();
        assert!(
            wait_until(1700, || {
                page.check();
                os.begin() == InputMode::Editable
            }),
            "{kind}"
        );
        let mut old = "";
        for next in [
            "Видно, как моросит.",
            "Видно, как светит",
            "Видно, как светит солнце.",
            "Видно, как светит солнце? Продолжаю.",
            "Видно, как светит солнце?",
            "",
        ] {
            page.check();
            os.revise(old, next).unwrap();
            wait_until(150, || false);
            page.check();
            os.revise(next, next)
                .expect("caret and text after revision");
            old = next;
        }
        let expected = format!("{} 0 до [] после", page.marker);
        assert!(
            wait_until(800, || page.title().starts_with(&expected)),
            "{kind}: unexpected selection or change to surrounding text"
        );
        os.end();
    }
}
