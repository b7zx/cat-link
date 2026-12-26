//! Writes what happens to a file that can be sent along when something's wrong. Never the invite.

use catlink_core::codec;
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

/// Older files are removed.
const KEEP: usize = 20;

#[derive(Clone)]
pub struct Log {
    file: Arc<Mutex<Option<File>>>,
    path: Option<PathBuf>,
    began: Instant,
}

/// The usual place for logs on this system.
fn folder() -> Option<PathBuf> {
    let set = |name: &str| env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        return Some(set("LOCALAPPDATA")?.join("Cat Link").join("logs"));
    }
    Some(set("XDG_STATE_HOME").or_else(|| Some(set("HOME")?.join(".local/state")))?.join("cat-link"))
}

/// Year, month, day, hour, minute and second in UTC.
fn date(seconds: u64) -> [u64; 6] {
    // Counts in years that begin in March, so the leap day comes last.
    let days = seconds / 86400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    [year + era * 400 + u64::from(month <= 2), month, day, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]
}

fn ours(name: &str) -> bool {
    name.strip_prefix("cat-link-").and_then(|n| n.strip_suffix(".txt")).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

fn create(folder: &Path, seconds: u64) -> io::Result<(File, PathBuf)> {
    fs::create_dir_all(folder)?;
    let mut old: Vec<PathBuf> =
        fs::read_dir(folder)?.flatten().filter(|e| e.file_name().to_str().is_some_and(ours)).map(|e| e.path()).collect();
    // The names sort by date.
    old.sort();
    for path in &old[..(old.len() + 1).saturating_sub(KEEP)] {
        let _ = fs::remove_file(path);
    }
    let [y, mo, d, h, mi, s] = date(seconds);
    let path = folder.join(format!("cat-link-{y}-{mo:02}-{d:02}-{h:02}{mi:02}{s:02}-{}.txt", std::process::id()));
    let mut file = File::create_new(&path)?;
    writeln!(file, "Cat Link {}, {}, {y}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} UTC", catlink_core::VERSION, env::consts::OS)?;
    Ok((file, path))
}

impl Log {
    /// Also notes crashes from here on. Without a place for the file, everything else still works.
    pub fn open() -> Self {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let made = folder().ok_or_else(|| io::Error::other("no folder for it")).and_then(|f| create(&f, now));
        let (file, path) = match made {
            Ok((file, path)) => (Some(file), Some(path)),
            Err(e) => {
                eprintln!("There won't be a log: {e}");
                (None, None)
            }
        };
        let log = Self { file: Arc::new(Mutex::new(file)), path, began: Instant::now() };
        let (crashes, usual) = (log.clone(), panic::take_hook());
        panic::set_hook(Box::new(move |info| {
            crashes.write(&format!("crash: {info}"));
            usual(info);
        }));
        log
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn write(&self, text: &str) {
        let mut file = self.file.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(file) = file.as_mut() {
            let _ = writeln!(file, "{:>8.2}  {}", self.began.elapsed().as_secs_f64(), codec::clean(text, 600));
        }
    }

    /// Also shows it.
    pub fn say(&self, text: &str) {
        println!("{text}");
        self.write(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), [1970, 1, 1, 0, 0, 0]);
        assert_eq!(date(951_782_400), [2000, 2, 29, 0, 0, 0]);
        assert_eq!(date(1_798_761_599), [2026, 12, 31, 23, 59, 59]);
        assert_eq!(date(1_798_761_600), [2027, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn only_old_logs_go() {
        let folder = env::temp_dir().join(format!("catlink-log-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("cat-link-join.txt"), "someone else's").unwrap();
        for n in 0..KEEP as u64 + 5 {
            create(&folder, n).unwrap();
        }
        let mut names: Vec<_> = fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        fs::remove_dir_all(&folder).unwrap();
        names.sort();
        assert_eq!(names.len(), KEEP + 1);
        assert!(names[0].starts_with("cat-link-1970-01-01-000005-"), "{}", names[0]);
        assert!(names.contains(&"cat-link-join.txt".to_owned()));
    }
}
