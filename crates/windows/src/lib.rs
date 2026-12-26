//! What Cat Link needs from Windows to share a program: its picture, its sound, and keys and mouse for it.
#![cfg(windows)]

pub mod capture;
mod graphics;
pub mod native;
pub mod pilot;
pub mod sound;
pub mod targets;
