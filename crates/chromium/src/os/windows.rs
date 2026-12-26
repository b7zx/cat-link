//! Windows: Edge is on every PC, and the browser gets its pipe by handle.

use std::{
    env,
    ffi::c_void,
    io::{self, PipeReader, PipeWriter},
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::PathBuf,
    process::Command,
};

const PLACES: &[(&str, &str)] = &[
    ("ProgramFiles(x86)", r"Microsoft\Edge\Application\msedge.exe"),
    ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
    ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
    ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
    ("LocalAppData", r"Google\Chrome\Application\chrome.exe"),
];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> *mut c_void;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

pub type Passed = (OwnedHandle, OwnedHandle);

pub fn find() -> Option<PathBuf> {
    PLACES.iter().filter_map(|(root, rest)| Some(PathBuf::from(env::var_os(root)?).join(rest))).find(|p| p.is_file())
}

pub fn runs(process: u32) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const INVALID_PARAMETER: u32 = 87;
    const TIMEOUT: u32 = 258;
    // SAFETY: plain system calls, and the handle is only used while it's open.
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, process);
        if handle.is_null() {
            // Anything else means it's there but out of reach.
            return GetLastError() != INVALID_PARAMETER;
        }
        let running = WaitForSingleObject(handle, 0) == TIMEOUT;
        CloseHandle(handle);
        running
    }
}

/// Tells the program which handles to read from and write to. They have to stay open until it has started.
pub fn pass(command: &mut Command, read: PipeReader, write: PipeWriter) -> io::Result<Passed> {
    const INHERIT: u32 = 1;
    let (read, write) = (OwnedHandle::from(read), OwnedHandle::from(write));
    for handle in [&read, &write] {
        // SAFETY: the handle is open.
        if unsafe { SetHandleInformation(handle.as_raw_handle(), INHERIT, INHERIT) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    command.arg(format!("--remote-debugging-io-pipes={},{}", read.as_raw_handle() as usize, write.as_raw_handle() as usize));
    Ok((read, write))
}
