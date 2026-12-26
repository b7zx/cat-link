#![cfg(any(target_os = "linux", windows))]
pub mod log;
pub mod play;
pub mod practice;
#[cfg(windows)]
pub mod share;
