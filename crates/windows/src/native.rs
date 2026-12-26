//! Small questions to Windows about windows and programs.

use std::{ffi::c_void, mem, ptr, sync::mpsc::Sender, thread};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                ClientToScreen, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
            },
        },
        Security::{
            GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_F9},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GetClassNameW, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect,
                GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, MSG, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
                WM_HOTKEY,
            },
        },
    },
    core::{HSTRING, PWSTR, w},
};

/// A window of another program. Only a number, so it can go to other threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(pub isize);

impl From<HWND> for Window {
    fn from(w: HWND) -> Self {
        Self(w.0 as isize)
    }
}

pub(crate) fn wide(r: &RECT) -> i32 {
    r.right - r.left
}

pub(crate) fn high(r: &RECT) -> i32 {
    r.bottom - r.top
}

pub(crate) fn has(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// `of * by / over`, rounded.
pub(crate) fn part(of: i32, by: i32, over: i32) -> i32 {
    ((i64::from(of) * i64::from(by) + i64::from(over / 2)) / i64::from(over)) as i32
}

struct Open(HANDLE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by us and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY, for all calls below: Windows checks window handles itself, and all pointers are to values that outlive the call.
impl Window {
    pub(crate) fn raw(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    pub fn foreground() -> Self {
        unsafe { GetForegroundWindow() }.into()
    }

    pub fn exists(self) -> bool {
        unsafe { IsWindow(Some(self.raw())) }.as_bool()
    }

    pub fn minimized(self) -> bool {
        unsafe { IsIconic(self.raw()) }.as_bool()
    }

    pub fn process(self) -> u32 {
        let mut id = 0;
        unsafe { GetWindowThreadProcessId(self.raw(), Some(&mut id)) };
        id
    }

    pub fn title(self) -> String {
        let mut text = [0; 512];
        let n = unsafe { GetWindowTextW(self.raw(), &mut text) };
        String::from_utf16_lossy(&text[..n.max(0) as usize])
    }

    pub fn class(self) -> String {
        let mut text = [0; 256];
        let n = unsafe { GetClassNameW(self.raw(), &mut text) };
        String::from_utf16_lossy(&text[..n.max(0) as usize])
    }

    pub(crate) fn more_style(self) -> isize {
        unsafe { GetWindowLongPtrW(self.raw(), GWL_EXSTYLE) }
    }

    pub(crate) fn cloaked(self) -> bool {
        let mut cloaked = 0i32;
        unsafe { DwmGetWindowAttribute(self.raw(), DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4) }.is_ok() && cloaked != 0
    }

    /// The window as it's seen, without the invisible edges it has for resizing.
    pub(crate) fn frame(self) -> RECT {
        let mut r = RECT::default();
        let size = mem::size_of::<RECT>() as u32;
        let asked = unsafe { DwmGetWindowAttribute(self.raw(), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size) };
        if asked.is_err() || wide(&r) <= 0 {
            let _ = unsafe { GetWindowRect(self.raw(), &mut r) };
        }
        r
    }

    pub(crate) fn client(self) -> RECT {
        let (mut r, mut p) = (RECT::default(), POINT::default());
        unsafe {
            let _ = GetClientRect(self.raw(), &mut r);
            let _ = ClientToScreen(self.raw(), &mut p);
        }
        RECT { left: r.left + p.x, right: r.right + p.x, top: r.top + p.y, bottom: r.bottom + p.y }
    }

    pub(crate) fn monitor(self) -> HMONITOR {
        unsafe { MonitorFromWindow(self.raw(), MONITOR_DEFAULTTONEAREST) }
    }

    pub(crate) fn screen(self) -> RECT {
        whole(self.monitor()).unwrap_or_else(|| self.frame())
    }

    /// Whether it covers its whole screen, the way full-screen games do.
    pub fn fills(self) -> bool {
        const SLACK: i32 = 16;
        let mut r = RECT::default();
        let monitor = unsafe { MonitorFromWindow(self.raw(), MONITOR_DEFAULTTONULL) };
        if self.minimized() || unsafe { GetWindowRect(self.raw(), &mut r) }.is_err() {
            return false;
        }
        let near = |past: i32| (0..=SLACK).contains(&past);
        whole(monitor).is_some_and(|s| near(s.left - r.left) && near(s.top - r.top) && near(r.right - s.right) && near(r.bottom - s.bottom))
    }

    /// Width and height of what gets shared.
    pub fn size(self, whole: bool) -> (u32, u32) {
        let r = if whole { self.screen() } else { self.frame() };
        (wide(&r).max(1) as u32, high(&r).max(1) as u32)
    }

    pub fn raise(self) {
        unsafe {
            if self.minimized() {
                let _ = ShowWindowAsync(self.raw(), SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.raw());
        }
    }
}

fn whole(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO { cbSize: mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    (!monitor.is_invalid() && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()).then_some(info.rcMonitor)
}

/// Sizes and places in real pixels, on every screen.
pub fn see_real_pixels() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn open(process: u32) -> Option<Open> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok().map(Open)
}

pub(crate) fn path_of(process: u32) -> String {
    let Some(handle) = open(process) else { return String::new() };
    let (mut text, mut n) = ([0u16; 1024], 1024);
    match unsafe { QueryFullProcessImageNameW(handle.0, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut n) } {
        Ok(()) => String::from_utf16_lossy(&text[..n as usize]),
        Err(_) => String::new(),
    }
}

fn integrity(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Open(token);
    let mut size = 0;
    let _ = unsafe { GetTokenInformation(token.0, TokenIntegrityLevel, None, 0, &mut size) };
    // As numbers of 8 bytes, because there's a pointer inside.
    let mut room = vec![0u64; (size as usize).div_ceil(8).max(2)];
    unsafe {
        GetTokenInformation(token.0, TokenIntegrityLevel, Some(room.as_mut_ptr().cast()), size, &mut size).ok()?;
        let sid = (*room.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        Some(*GetSidSubAuthority(sid, u32::from(count).checked_sub(1)?))
    }
}

/// Windows doesn't pass keys to programs that run with more rights than this one.
pub(crate) fn out_of_reach(process: u32) -> bool {
    let theirs = open(process).and_then(|p| integrity(p.0));
    let mine = integrity(unsafe { GetCurrentProcess() });
    !matches!((theirs, mine), (Some(t), Some(m)) if t <= m)
}

/// The name a program gives itself.
pub(crate) fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    let (mut found, mut n) = (ptr::null_mut::<c_void>(), 0);
    unsafe {
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut found, &mut n).as_bool() || n < 4 {
            return None;
        }
        let [language, page] = found.cast::<[u16; 2]>().read_unaligned();
        let key = HSTRING::from(format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &key, &mut found, &mut n).as_bool() || n == 0 {
            return None;
        }
        let text: Vec<u16> = (0..n as usize).map(|i| found.cast::<u16>().add(i).read_unaligned()).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&text).trim().to_owned()).filter(|t| !t.is_empty())
    }
}

/// Sends `press` whenever Ctrl+Shift+F9 is pressed anywhere on this PC, until the program ends.
pub fn hotkey<T: Clone + Send + 'static>(to: Sender<T>, press: T) {
    thread::spawn(move || unsafe {
        if RegisterHotKey(None, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, u32::from(VK_F9.0)).is_err() {
            return;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_HOTKEY && to.send(press.clone()).is_err() {
                return;
            }
        }
    });
}
