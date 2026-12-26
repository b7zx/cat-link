//! Presses keys and moves the mouse for the friend, but only in the shared program.

use crate::native::{Window, has, high, part, wide};
use catlink_core::{
    keymap::{self, Held},
    session::{self, Pointer},
    settings::PadMap,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{BITMAP, DeleteObject, GetBitmapBits, GetObjectW, HBITMAP},
        System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
                KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VSC_TO_VK_EX, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
                MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP,
                MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                CURSORINFO, GA_ROOT, GetAncestor, GetClipCursor, GetCursorInfo, GetCursorPos, GetIconInfo, GetSystemMetrics, HCURSOR,
                HTCLIENT, ICONINFO, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
                SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NCHITTEST, WindowFromPoint,
            },
        },
    },
    core::w,
};

pub struct Pilot {
    window: Window,
    process: u32,
    whole: bool,
    pad: PadMap,
    /// Which devices hold a key. It goes up when the last one lets go.
    held: BTreeMap<String, BTreeSet<String>>,
    buttons: BTreeSet<u8>,
    /// The friend points at the frame of the window, where clicks could close or move it.
    off_client: bool,
    last: Option<(i32, i32)>,
    /// The last cursor that was looked at, when, and whether it's invisible.
    judged: Option<(HCURSOR, Instant, bool)>,
    fills: bool,
    filled: Option<Instant>,
}

// SAFETY: the only thing in the way is the cursor handle, which is just a number here.
unsafe impl Send for Pilot {}

fn metric(what: windows::Win32::UI::WindowsAndMessaging::SYSTEM_METRICS_INDEX) -> i32 {
    // SAFETY: only a question.
    unsafe { GetSystemMetrics(what) }
}

fn send(input: INPUT) {
    // SAFETY: the size is that of the one input given.
    unsafe { SendInput(&[input], mem::size_of::<INPUT>() as i32) };
}

fn send_mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    let mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, ..Default::default() };
    send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
}

fn send_key(scan: u16, down: bool) {
    let extended = scan > 0xFF;
    let code = scan & 0xFF;
    // SAFETY: only a question.
    let key = unsafe { MapVirtualKeyW(u32::from(if extended { 0xE000 | code } else { code }), MAPVK_VSC_TO_VK_EX) };
    let none = KEYBD_EVENT_FLAGS(0);
    let flags = KEYEVENTF_SCANCODE | if extended { KEYEVENTF_EXTENDEDKEY } else { none } | if down { none } else { KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(key as u16), wScan: code, dwFlags: flags, ..Default::default() };
    send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
}

fn send_button(which: u8, down: bool) {
    // Windows swaps them once more for people who use the mouse with the left hand.
    let which = if matches!(which, 0 | 2) && metric(SM_SWAPBUTTON) != 0 { 2 - which } else { which };
    let (press, release, data) = match which {
        0 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        1 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        2 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        _ => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, i32::from(which) - 2),
    };
    send_mouse(0, 0, data, if down { press } else { release });
}

fn pressed(key: VIRTUAL_KEY) -> bool {
    // SAFETY: only a question.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Password managers and others mark what they copy, so it isn't kept anywhere.
fn copied_secret() -> bool {
    // SAFETY: constant names, and only questions.
    unsafe {
        [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("Clipboard Viewer Ignore")]
            .into_iter()
            .map(|n| RegisterClipboardFormatW(n))
            .any(|f| f != 0 && IsClipboardFormatAvailable(f).is_ok())
    }
}

fn bits(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let mut shape = BITMAP::default();
    // SAFETY: the sizes are those of the places written to.
    unsafe {
        if bitmap.is_invalid() || GetObjectW(bitmap.into(), mem::size_of::<BITMAP>() as i32, Some((&raw mut shape).cast())) == 0 {
            return None;
        }
        let mut bits = vec![0u8; (shape.bmWidthBytes * shape.bmHeight).max(0) as usize];
        (GetBitmapBits(bitmap, bits.len() as i32, bits.as_mut_ptr().cast()) > 0).then_some(bits)
    }
}

/// Some games don't hide the pointer but give it a picture with nothing in it.
fn empty(cursor: HCURSOR) -> bool {
    let mut info = ICONINFO::default();
    // SAFETY: the bitmaps belong to us and are deleted once.
    unsafe {
        if GetIconInfo(cursor.into(), &mut info).is_err() {
            return false;
        }
        let (mask, color) = (bits(info.hbmMask), bits(info.hbmColor));
        let _ = DeleteObject(info.hbmMask.into());
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        let every = |bits: &[u8], value| bits.iter().all(|b| *b == value);
        match (mask, color) {
            (None, _) => false,
            (Some(mask), None) => every(&mask[..mask.len() / 2], 255) && every(&mask[mask.len() / 2..], 0),
            (Some(mask), Some(color)) => every(&mask, 255) && every(&color, 0),
        }
    }
}

impl Pilot {
    pub fn new(window: Window, process: u32, whole: bool, pad: PadMap) -> Self {
        Self {
            window,
            process,
            whole,
            pad,
            held: BTreeMap::new(),
            buttons: BTreeSet::new(),
            off_client: false,
            last: None,
            judged: None,
            fills: false,
            filled: None,
        }
    }

    /// Whether keys would reach the shared program right now.
    pub fn ready(&self) -> bool {
        self.whole || (Window::foreground() == self.window && self.window.process() == self.process && !self.window.minimized())
    }

    fn fills(&mut self) -> bool {
        if self.filled.is_none_or(|t| t.elapsed() > Duration::from_millis(240)) {
            self.filled = Some(Instant::now());
            self.fills = !self.whole && self.window.fills();
        }
        self.fills
    }

    fn holding(&self, key: VIRTUAL_KEY, codes: [&str; 2]) -> bool {
        pressed(key) || codes.iter().any(|c| self.held.contains_key(*c))
    }

    fn press(&mut self, code: &str, source: &str, down: bool) {
        let Some(scan) = keymap::scan(code, self.whole) else { return };
        if !down {
            let Some(sources) = self.held.get_mut(code) else { return };
            if sources.remove(source) && sources.is_empty() {
                self.held.remove(code);
                send_key(scan, false);
            }
            return;
        }
        let held = Held {
            alt: self.holding(VK_MENU, ["AltLeft", "AltRight"]),
            ctrl: self.holding(VK_CONTROL, ["ControlLeft", "ControlRight"]),
            shift: self.holding(VK_SHIFT, ["ShiftLeft", "ShiftRight"]),
            meta: pressed(VK_LWIN) || pressed(VK_RWIN),
        };
        let pastes = (held.ctrl && code == "KeyV") || (held.shift && code == "Insert");
        let refused =
            if self.whole { held.ctrl && held.shift && code == "F9" } else { keymap::reserved(code, held) || (pastes && copied_secret()) };
        if !self.ready() || refused {
            return;
        }
        let sources = self.held.entry(code.to_owned()).or_default();
        let first = sources.is_empty();
        let added = sources.insert(source.to_owned());
        // A held key repeats, a held controller button doesn't.
        if first || (!added && source == "keyboard") {
            send_key(scan, true);
        }
    }

    fn field(&self) -> RECT {
        if self.whole { self.window.screen() } else { self.window.frame() }
    }

    fn hidden(&mut self, c: &CURSORINFO) -> bool {
        if c.flags.0 == 0 || c.hCursor.is_invalid() {
            return true;
        }
        let mut clip = RECT::default();
        // SAFETY: only a question.
        if unsafe { GetClipCursor(&mut clip) }.is_ok() && wide(&clip) <= 2 && high(&clip) <= 2 {
            return true;
        }
        match self.judged {
            Some((cursor, at, empty)) if cursor == c.hCursor && at.elapsed() < Duration::from_secs(1) => empty,
            _ => {
                let now = empty(c.hCursor);
                self.judged = Some((c.hCursor, Instant::now(), now));
                now
            }
        }
    }

    fn point_at(&mut self, x: i32, y: i32) {
        let f = self.field();
        let c = if self.whole { f } else { self.window.client() };
        if wide(&c) <= 0 || high(&c) <= 0 {
            return;
        }
        let p = POINT { x: f.left + part(x, wide(&f) - 1, 65535), y: f.top + part(y, high(&f) - 1, 65535) };
        self.off_client = !has(&c, p);
        let (x, y) = (p.x.clamp(c.left, c.right - 1), p.y.clamp(c.top, c.bottom - 1));
        let across = |at: i32, from: i32, size: i32| (f64::from(at - from) * 65536.0 / f64::from(size.max(1))).ceil() as i32;
        let dx = across(x, metric(SM_XVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN));
        let dy = across(y, metric(SM_YVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN));
        send_mouse(dx, dy, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK);
    }

    /// Whether a click would land inside the shared program, and not on its frame or on a window above it.
    fn over_window(&mut self) -> bool {
        const LETS_CLICKS_THROUGH: isize = 0x20;
        if self.whole {
            return true;
        }
        let (fills, mut p) = (self.fills(), POINT::default());
        // SAFETY: only questions, the last one with a time limit.
        unsafe {
            if (!fills && self.off_client) || GetCursorPos(&mut p).is_err() {
                return false;
            }
            let under = Window::from(GetAncestor(WindowFromPoint(p), GA_ROOT));
            if under != self.window {
                return fills && under.0 != 0 && (under.more_style() & LETS_CLICKS_THROUGH != 0 || under.process() == self.process);
            }
            if fills {
                return true;
            }
            let (at, mut hit) = (LPARAM(((p.y << 16) | (p.x & 0xFFFF)) as isize), 0);
            let answered = SendMessageTimeoutW(self.window.raw(), WM_NCHITTEST, WPARAM(0), at, SMTO_ABORTIFHUNG, 60, Some(&mut hit));
            answered.0 != 0 && hit == HTCLIENT as usize
        }
    }
}

impl session::Pilot for Pilot {
    fn key(&mut self, code: &str, down: bool) {
        self.press(code, "keyboard", down);
    }

    fn pad(&mut self, control: &str, down: bool) {
        let Some(code) = self.pad.get(control).cloned() else { return };
        match code.strip_prefix("Mouse").and_then(|n| n.parse().ok()) {
            Some(which) => self.button(which, down),
            None => self.press(&code, control, down),
        }
    }

    fn button(&mut self, which: u8, down: bool) {
        if down {
            if self.buttons.contains(&which) || !self.ready() || !self.over_window() {
                return;
            }
            self.buttons.insert(which);
        } else if !self.buttons.remove(&which) {
            return;
        }
        send_button(which, down);
    }

    fn wheel(&mut self, dx: i32, dy: i32) {
        if (dx, dy) == (0, 0) || !self.ready() || !self.over_window() {
            return;
        }
        if dy != 0 {
            send_mouse(0, 0, dy, MOUSEEVENTF_WHEEL);
        }
        if dx != 0 {
            send_mouse(0, 0, dx, MOUSEEVENTF_HWHEEL);
        }
    }

    fn steer(&mut self, dx: i32, dy: i32, x: i32, y: i32) {
        if !self.ready() {
            return;
        }
        if x >= 0 && !self.pointer().hidden {
            if self.last != Some((x, y)) {
                self.point_at(x, y);
                self.last = Some((x, y));
            }
            return;
        }
        self.last = None;
        if (dx, dy) != (0, 0) {
            self.off_client = false;
            send_mouse(dx, dy, 0, MOUSEEVENTF_MOVE);
        }
    }

    fn pointer(&mut self) -> Pointer {
        let mut c = CURSORINFO { cbSize: mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        // SAFETY: the size is set as Windows wants it.
        if unsafe { GetCursorInfo(&mut c) }.is_err() {
            return Pointer { hidden: false, at: None };
        }
        let (f, p) = (self.field(), c.ptScreenPos);
        let inside = wide(&f) > 1 && high(&f) > 1 && has(&f, p);
        let at = inside.then(|| (part(p.x - f.left, 65535, wide(&f) - 1), part(p.y - f.top, 65535, high(&f) - 1)));
        Pointer { hidden: self.hidden(&c), at }
    }

    fn release_all(&mut self) {
        for code in mem::take(&mut self.held).into_keys() {
            if let Some(scan) = keymap::scan(&code, true) {
                send_key(scan, false);
            }
        }
        for which in mem::take(&mut self.buttons) {
            send_button(which, false);
        }
    }
}

impl Drop for Pilot {
    fn drop(&mut self) {
        session::Pilot::release_all(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catlink_core::{session::Pilot as _, settings::default_pad};
    use std::{sync::Mutex, thread};
    use windows::Win32::{
        Foundation::{HWND, LRESULT},
        UI::WindowsAndMessaging::*,
    };

    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    unsafe extern "system" fn note(w: HWND, what: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        let scan = (b.0 >> 16) & 0x1FF;
        let text = match what {
            WM_KEYDOWN | WM_SYSKEYDOWN => format!("down {scan:x}"),
            WM_KEYUP | WM_SYSKEYUP => format!("up {scan:x}"),
            WM_LBUTTONDOWN => format!("click {} {}", b.0 & 0xFFFF, b.0 >> 16),
            WM_LBUTTONUP => "let go".into(),
            WM_MOUSEWHEEL => format!("wheel {}", (a.0 >> 16) as i16),
            _ => return unsafe { DefWindowProcW(w, what, a, b) },
        };
        SEEN.lock().unwrap().push(text);
        LRESULT(0)
    }

    fn wait() -> Vec<String> {
        let mut m = MSG::default();
        for _ in 0..30 {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            thread::sleep(Duration::from_millis(10));
        }
        mem::take(&mut SEEN.lock().unwrap())
    }

    #[test]
    #[ignore = "presses keys and moves the mouse on this PC"]
    fn input_only_reaches_the_shared_program() {
        let window = |title| unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(note),
                lpszClassName: w!("catlink-test"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("catlink-test"), title, style, 100, 100, 400, 300, None, None, None, None).unwrap()
        };
        let other = window(w!("other"));
        let shared = window(w!("shared"));
        let mut pilot = Pilot::new(shared.into(), std::process::id(), false, default_pad());
        unsafe { SetForegroundWindow(shared) }.unwrap();
        wait();
        assert!(pilot.ready());
        pilot.key("KeyW", true);
        pilot.key("ArrowUp", true);
        pilot.key("KeyW", false);
        assert_eq!(wait(), ["down 11", "down 148", "up 11"]);
        // Nothing stays pressed. The mouse has its own turn below, as Wine lets go of keys when it moves.
        pilot.release_all();
        assert_eq!(wait(), ["up 148"]);

        // A program without a pointer gets movement instead of places.
        unsafe { SetCursor(None) };
        assert!(pilot.pointer().hidden);
        unsafe { SetCursor(Some(LoadCursorW(None, IDC_ARROW).unwrap())) };
        let shown = pilot.pointer();
        assert!(!shown.hidden, "{shown:?}");

        let middle = 65535 / 2;
        pilot.steer(0, 0, middle, middle);
        pilot.button(0, true);
        pilot.wheel(0, -120);
        let seen = wait();
        let c = pilot.window.client();
        assert!(seen.len() == 2 && seen[0].starts_with("click ") && seen[1] == "wheel -120", "{seen:?}");
        let at: Vec<i32> = seen[0][6..].split(' ').map(|n| n.parse().unwrap()).collect();
        assert!((at[0] - wide(&c) / 2).abs() < 12 && (at[1] - high(&c) / 2).abs() < 30, "{seen:?}");

        pilot.release_all();
        assert_eq!(wait(), ["let go"]);

        // Nothing gets in once another window is in front.
        unsafe { SetForegroundWindow(other) }.unwrap();
        wait();
        assert!(!pilot.ready());
        pilot.key("KeyW", true);
        pilot.button(0, true);
        pilot.wheel(0, 120);
        assert_eq!(wait(), Vec::<String>::new());

        // The top of a window has buttons that could close it.
        unsafe { SetForegroundWindow(shared) }.unwrap();
        wait();
        pilot.steer(0, 0, middle, 100);
        pilot.button(0, true);
        assert_eq!(wait(), Vec::<String>::new());
    }
}
