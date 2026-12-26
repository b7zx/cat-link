//! What the standard library can't do for us.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

pub use system::{find, pass, runs};

use catlink_core::codec;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process,
};

const PREFIX: &str = "catlink-";

/// A folder only this user can open, gone when dropped.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn create() -> io::Result<Self> {
        forget_old(&env::temp_dir());
        let path = env::temp_dir().join(format!("{PREFIX}{}-{}", process::id(), codec::token()));
        // Fails if anything is there already, a link included.
        #[cfg_attr(windows, allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        // On Windows the folder for temporary files already belongs to one user.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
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
        let Ok(pid) = pid.parse() else { continue };
        let ours = token.len() == codec::TOKEN_LENGTH && entry.file_type().is_ok_and(|t| t.is_dir());
        if ours && !runs(pid) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_private_and_go_away() {
        let folder = Folder::create().unwrap();
        let path = folder.0.clone();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions()) & 0o777, 0o700);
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
