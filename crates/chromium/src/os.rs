//! The two things the standard library can't do for us.

use catlink_core::codec;
use std::{
    env, fs, io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{fs::DirBuilderExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{self, Command},
};

const PREFIX: &str = "catlink-";

/// A folder only this user can open, gone when dropped.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn create() -> io::Result<Self> {
        forget_old(&env::temp_dir());
        let path = env::temp_dir().join(format!("{PREFIX}{}-{}", process::id(), codec::token()));
        // Fails if anything is there already, a link included.
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // The browser's last helpers may still be writing.
        for _ in 0..10 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// Folders of runs that were stopped the hard way.
fn forget_old(folder: &Path) {
    let Ok(all) = fs::read_dir(folder) else { return };
    for entry in all.flatten() {
        let name = entry.file_name();
        let Some((pid, token)) = name.to_str().and_then(|n| n.strip_prefix(PREFIX)).and_then(|n| n.split_once('-')) else { continue };
        let ours = pid.parse::<u32>().is_ok() && token.len() == codec::TOKEN_LENGTH && entry.file_type().is_ok_and(|t| t.is_dir());
        if ours && !Path::new("/proc").join(pid).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

unsafe extern "C" {
    fn dup2(from: i32, to: i32) -> i32;
    fn fcntl(fd: i32, what: i32, value: i32) -> i32;
}
const F_DUPFD_CLOEXEC: i32 = 1030;

/// Gives the program `read` as file 3 and `write` as file 4, where Chromium expects its pipe.
pub fn pass(command: &mut Command, read: OwnedFd, write: OwnedFd) {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn folders_are_private_and_go_away() {
        let folder = Folder::create().unwrap();
        let path = folder.0.clone();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o700);
        fs::write(path.join("file"), "x").unwrap();
        drop(folder);
        assert!(!path.exists());
    }

    #[test]
    fn only_our_dead_folders_are_removed() {
        let home = Folder::create().unwrap();
        let token = codec::token();
        // No process gets a number this high.
        let dead = format!("{PREFIX}4294967295-{token}");
        let keep = [format!("{PREFIX}{}-{token}", process::id()), format!("{PREFIX}test"), format!("{PREFIX}4294967295-x"), "other".into()];
        for name in keep.iter().chain([&dead]) {
            fs::create_dir(home.0.join(name)).unwrap();
        }
        forget_old(&home.0);
        assert!(!home.0.join(dead).exists());
        assert!(keep.iter().all(|n| home.0.join(n).exists()));
    }
}
