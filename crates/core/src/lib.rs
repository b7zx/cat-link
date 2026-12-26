//! The parts of Cat Link that are the same on every system.

pub mod codec;
pub mod hands;
pub mod input;
pub mod invite;
pub mod keymap;
pub mod link;
pub mod session;
pub mod settings;
pub mod visit;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
