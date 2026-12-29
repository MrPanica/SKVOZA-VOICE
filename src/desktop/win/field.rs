//! Verification for editing hypotheses. Never erase an unverified suffix.
use super::super::WriteError;
use super::{InputMode, blocked_edit, gui_info, wide};
use windows::Win32::{System::Com::*, UI::Accessibility::*};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Controls::*, WindowsAndMessaging::*},
};

pub struct Apartment(bool);
impl Apartment {
    pub fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

const CHANGED: &str = "Поле изменилось";
const BEGIN: TextPatternRangeEndpoint = TextPatternRangeEndpoint_Start;
const END: TextPatternRangeEndpoint = TextPatternRangeEndpoint_End;

pub enum Field {
    Edit {
        hwnd: HWND,
        start: usize,
    },
    Automation {
        client: IUIAutomation2,
        element: IUIAutomationElement,
        caret: IUIAutomationTextRange,
    },
}

fn send(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<usize> {
    let mut result = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            msg,
            wp,
            lp,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            150,
            &mut result,
        )
    };
    (ok != 0).then_some(result)
}
fn position(hwnd: HWND) -> Option<usize> {
    let (mut a, mut b) = (u32::MAX, u32::MAX);
    send(
        hwnd,
        EM_GETSEL,
        (&raw mut a) as usize,
        (&raw mut b) as isize,
    )?;
    (a == b && a < 1_048_576).then_some(a as usize)
}

fn selection(element: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
    unsafe {
        let pattern: IUIAutomationTextPattern =
            element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let ranges = pattern.GetSelection().ok()?;
        if ranges.Length().ok()? != 1 {
            return None;
        }
        let caret = ranges.GetElement(0).ok()?;
        (caret.CompareEndpoints(BEGIN, &caret, END).ok()? == 0).then_some(caret)
    }
}

/// Extend a detached range, never the application's real selection.
fn verify_before(caret: &IUIAutomationTextRange, text: &str) -> Result<(), &'static str> {
    let count = i32::try_from(text.chars().count()).map_err(|_| CHANGED)?;
    unsafe {
        let range = caret.Clone().map_err(|_| CHANGED)?;
        if range
            .MoveEndpointByUnit(BEGIN, TextUnit_Character, -count)
            .ok()
            != Some(-count)
            || !range
                .GetText(-1)
                .is_ok_and(|s| s.iter().copied().eq(text.encode_utf16()))
        {
            return Err(CHANGED);
        }
    }
    Ok(())
}

fn read_only(element: &IUIAutomationElement) -> bool {
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .is_ok_and(|value| !value.CurrentIsReadOnly().is_ok_and(|v| !v.as_bool()))
    }
}

fn automation() -> Option<(InputMode, Option<Field>)> {
    unsafe {
        let client: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = client.SetConnectionTimeout(240);
        let _ = client.SetTransactionTimeout(160);
        let element = client.GetFocusedElement().ok()?;
        if !element.CurrentIsPassword().is_ok_and(|v| !v.as_bool()) {
            return Some((InputMode::Blocked, None));
        }
        let kind = element.CurrentControlType().ok()?;
        if kind != UIA_EditControlTypeId && kind != UIA_DocumentControlTypeId {
            return None;
        }
        if read_only(&element) {
            return Some((InputMode::Blocked, None));
        }
        let caret = selection(&element)?;
        Some((
            InputMode::Editable,
            Some(Field::Automation {
                client,
                element,
                caret,
            }),
        ))
    }
}
pub fn capture() -> (InputMode, Option<Field>) {
    let (_, g) = gui_info();
    let hwnd = g.hwndFocus;
    if blocked_edit(hwnd) {
        return (InputMode::Blocked, None);
    }
    if !hwnd.is_null() {
        let mut class = [0; 64];
        let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), 64) };
        if String::from_utf16_lossy(&class[..n as usize]).eq_ignore_ascii_case("Edit") {
            if let Some(start) = position(hwnd) {
                return (InputMode::Editable, Some(Field::Edit { hwnd, start }));
            }
            return (InputMode::Append, None);
        }
    }
    automation().unwrap_or((InputMode::Append, None))
}

/// A keyboard edit is valid only for the collapsed caret and verified text
/// observed by prepare. Never post it later or retry a partially sent batch.
pub(super) struct Revision<'a> {
    pub backspaces: usize,
    pub suffix: &'a str,
}

// Backspace can erase a whole grapheme in a single keystroke. Limit deletion
// to simple characters used by our three dictation languages. In particular,
// never count a combining mark, surrogate pair or joiner as a separate key.
fn backspaces(text: &str) -> Result<usize, &'static str> {
    let mut count = 0;
    for c in text.chars() {
        match c {
            ' '..='~'
            | '\u{0400}'..='\u{045f}'
            | 'Ґ'
            | 'ґ'
            | '«'
            | '»'
            | '–'
            | '—'
            | '…'
            | '‘'
            | '’'
            | '“'
            | '”'
            | '„'
            | '№' => count += 1,
            _ => return Err(CHANGED),
        }
    }
    Ok(count)
}

impl Field {
    /// Native Edit replacements are synchronous. For UIA, inspect ranges
    /// without changing the selection: Chromium reports Select asynchronously.
    pub fn prepare<'a>(&self, old: &str, new: &'a str) -> Result<Option<Revision<'a>>, WriteError> {
        let common = super::super::common_bytes(old, new);
        let suffix = &new[common..];
        let previous = &old[common..];
        match self {
            Self::Edit { hwnd, start } => {
                let hwnd = *hwnd;
                let end = start + old.encode_utf16().count();
                if gui_info().1.hwndFocus != hwnd
                    || blocked_edit(hwnd)
                    || position(hwnd) != Some(end)
                {
                    return Err(CHANGED.into());
                }
                if !old.is_empty() {
                    let mut buf = vec![0u16; end + 1];
                    let n = send(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)
                        .ok_or(CHANGED)?;
                    if n < end || !buf[*start..end].iter().copied().eq(old.encode_utf16()) {
                        return Err(CHANGED.into());
                    }
                }
                if old == new {
                    return Ok(None);
                }
                if gui_info().1.hwndFocus != hwnd || position(hwnd) != Some(end) {
                    return Err(CHANGED.into());
                }
                let from = end - previous.encode_utf16().count();
                if from != end {
                    send(hwnd, EM_SETSEL, from, end as isize).ok_or(CHANGED)?;
                }
                let text = wide(suffix);
                send(hwnd, EM_REPLACESEL, 1, text.as_ptr() as isize).ok_or(CHANGED)?;
                if position(hwnd) != Some(from + suffix.encode_utf16().count()) {
                    return Err("Проверьте поле ввода".into());
                }
                Ok(None)
            }
            Self::Automation {
                client,
                element,
                caret,
            } => unsafe {
                let current = client.GetFocusedElement().map_err(|_| CHANGED)?;
                if !client
                    .CompareElements(&current, element)
                    .is_ok_and(|b| b.as_bool())
                    || !current.CurrentIsPassword().is_ok_and(|b| !b.as_bool())
                    || read_only(&current)
                {
                    return Err(CHANGED.into());
                }
                let now = selection(&current).ok_or(CHANGED)?;
                if old.is_empty() {
                    if now.CompareEndpoints(BEGIN, caret, BEGIN).ok() != Some(0) {
                        return Err(CHANGED.into());
                    }
                } else {
                    verify_before(&now, old).map_err(|_| WriteError::Unconfirmed)?;
                }
                if old == new {
                    return Ok(None);
                }
                let backspaces = backspaces(previous)?;
                if backspaces > 0 {
                    // Verify the live caret again immediately before dispatch.
                    let latest = client.GetFocusedElement().map_err(|_| CHANGED)?;
                    if !client
                        .CompareElements(&latest, element)
                        .is_ok_and(|b| b.as_bool())
                        || !latest.CurrentIsPassword().is_ok_and(|b| !b.as_bool())
                    {
                        return Err(CHANGED.into());
                    }
                    let live = selection(&latest).ok_or(CHANGED)?;
                    if live.CompareEndpoints(BEGIN, &now, BEGIN).ok() != Some(0) {
                        return Err(CHANGED.into());
                    }
                    verify_before(&live, previous)?;
                }
                Ok(Some(Revision { backspaces, suffix }))
            },
        }
    }
}

#[test]
fn count_keys_only_for_simple_text() {
    assert_eq!(backspaces(""), Ok(0));
    assert_eq!(backspaces("Ёж. Ґрунт!"), Ok(10));
    assert_eq!(backspaces("«Hello»…"), Ok(8));
    for text in ["е\u{301}", "🦔", "a\u{200d}b", "\r\n", "\t"] {
        assert_eq!(backspaces(text), Err(CHANGED));
    }
}
