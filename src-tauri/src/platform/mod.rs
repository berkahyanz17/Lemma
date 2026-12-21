//! Everything that talks to the operating system directly lives here, so a build problem on one
//! system points at this folder. `win` is the Windows code (media sessions, audio capture,
//! Win32 calls, master volume); `other` stands in elsewhere (demo media source, no-op calls).
//! Callers use the functions below and need no `cfg` of their own, except where they hold a window
//! handle (those call `platform::win::win32` under `#[cfg(windows)]`).

#[cfg(not(windows))]
pub mod other;
#[cfg(windows)]
pub mod win;

#[cfg(not(windows))]
pub use other::demo::Reader;
#[cfg(windows)]
pub use win::gsmtc::Reader;

/// Change the system volume by `steps` notches (the volume keys).
pub fn volume_keys(steps: i32) {
    #[cfg(windows)]
    win::win32::volume_keys(steps);
    #[cfg(not(windows))]
    let _ = steps;
}

/// Is a fullscreen app or game in front?
pub fn fullscreen_app_running() -> bool {
    #[cfg(windows)]
    {
        win::win32::fullscreen_app_running()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Register a global hotkey (modifier bits and virtual key as in `hotkeys`).
pub fn register_hotkey(id: i32, mods: u32, vk: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::win32::register_hotkey(id, mods, vk)
    }
    #[cfg(not(windows))]
    {
        let _ = (id, mods, vk);
        Err("global hotkeys need Windows".into())
    }
}

/// Wait for the next registered hotkey; None when the loop ends.
pub fn next_hotkey() -> Option<i32> {
    #[cfg(windows)]
    {
        win::win32::next_hotkey()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The system master volume as a fraction 0..1.
pub fn system_volume() -> Option<f32> {
    #[cfg(windows)]
    {
        win::volume::get()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn set_system_volume(level: f32) {
    #[cfg(windows)]
    win::volume::set(level);
    #[cfg(not(windows))]
    let _ = level;
}
