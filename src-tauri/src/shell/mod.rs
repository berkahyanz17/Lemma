//! The app shell: overlay window and tray, Win32 helpers, single instance and autostart,
//! live settings, data folder, crash log.

pub mod crash;
pub mod hit;
pub mod overlay;
pub mod paths;
pub mod settings;
pub mod startup;
#[cfg(windows)]
pub mod win32;
