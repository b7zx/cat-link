//! Linux: programs on the PATH, and a pipe on the files 3 and 4.

use std::{
    env,
    io::{self, PipeReader, PipeWriter},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};

const NAMES: &[&str] =
    &["chromium-browser", "chromium", "google-chrome-stable", "google-chrome", "brave-browser", "microsoft-edge-stable", "vivaldi-stable"];

pub fn find() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = env::split_paths(&env::var_os("PATH")?).collect();
    NAMES.iter().flat_map(|n| folders.iter().map(move |f| f.join(n))).find(|p| p.is_file())
}

pub fn runs(process: u32) -> bool {
    Path::new("/proc").join(process.to_string()).exists()
}

unsafe extern "C" {
    fn dup2(from: i32, to: i32) -> i32;
    fn fcntl(fd: i32, what: i32, value: i32) -> i32;
}
const F_DUPFD_CLOEXEC: i32 = 1030;

/// Gives the program `read` as file 3 and `write` as file 4, where Chromium expects its pipe.
pub fn pass(command: &mut Command, read: PipeReader, write: PipeWriter) -> io::Result<()> {
    let (read, write) = (OwnedFd::from(read), OwnedFd::from(write));
    let place = move || {
        // First out of the way, as either may already sit on 3 or 4.
        let mut high = [0; 2];
        for (to, fd) in high.iter_mut().zip([&read, &write]) {
            // SAFETY: plain system calls on files that this closure owns.
            *to = unsafe { fcntl(fd.as_raw_fd(), F_DUPFD_CLOEXEC, 10) };
            if *to < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        for (from, to) in high.into_iter().zip([3, 4]) {
            // SAFETY: as above. The copy stays open in the new program, all others close by themselves.
            if unsafe { dup2(from, to) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    };
    // SAFETY: runs between fork and exec, and only makes calls that are allowed there.
    unsafe { command.pre_exec(place) };
    Ok(())
}
