//! Everything that talks to the operating system directly lives here, so a build problem on one
//! system points at this folder. `win` is the Windows code (media sessions, audio capture,
//! Win32 calls, master volume); `other` stands in elsewhere (demo media source, no-op calls).
//! Callers use the functions below and need no `cfg` of their own, except where they hold a window
//! handle (those call `platform::win::win32` under `#[cfg(windows)]`).

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(not(any(windows, target_os = "linux")))]
pub mod other;
#[cfg(windows)]
pub mod win;

#[cfg(target_os = "linux")]
pub use linux::mpris::Reader;
#[cfg(not(any(windows, target_os = "linux")))]
pub use other::demo::Reader;
#[cfg(windows)]
pub use win::gsmtc::Reader;

/// Change the system volume by `steps` notches (the volume keys).
pub fn volume_keys(steps: i32) {
    #[cfg(windows)]
    win::win32::volume_keys(steps);
    #[cfg(target_os = "linux")]
    linux::sys::volume_keys(steps);
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = steps;
}

/// Is a fullscreen app or game in front? (Not detected on Linux.)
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

/// Register a global hotkey (modifier bits and virtual key as in `hotkeys`; `action` is its name
/// in `config.json`). KDE takes it at once; for GNOME they are queued and written to its shortcut
/// settings by the first `next_hotkey()`.
pub fn register_hotkey(id: i32, action: &str, mods: u32, vk: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = action;
        win::win32::register_hotkey(id, mods, vk)
    }
    #[cfg(target_os = "linux")]
    {
        let combo = crate::hotkeys::Combo { mods, vk };
        if linux::kde::session_is_kde() {
            linux::kde::register(id, action, combo)
        } else {
            linux::gnome::register(id, combo)
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (id, action, mods, vk);
        Err("global hotkeys are not available on this system".into())
    }
}

/// Wait for the next registered hotkey; None when the loop ends.
pub fn next_hotkey() -> Option<i32> {
    #[cfg(windows)]
    {
        win::win32::next_hotkey()
    }
    #[cfg(target_os = "linux")]
    {
        if linux::kde::session_is_kde() {
            static TIDY: std::sync::Once = std::sync::Once::new();
            TIDY.call_once(linux::kde::forget_unused);
            linux::gnome::wait()
        } else {
            linux::gnome::next()
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// A hotkey pressed in another process (`lemma --hotkey N`) reached this one (Linux only).
pub fn push_hotkey(id: i32) {
    #[cfg(target_os = "linux")]
    linux::gnome::push(id);
    #[cfg(not(target_os = "linux"))]
    let _ = id;
}

/// Give registered hotkeys back before quitting (only KDE keeps hold of them otherwise).
pub fn release_hotkeys() {
    #[cfg(target_os = "linux")]
    linux::kde::release();
}

/// The system master volume as a fraction 0..1.
pub fn system_volume() -> Option<f32> {
    #[cfg(windows)]
    {
        win::volume::get()
    }
    #[cfg(target_os = "linux")]
    {
        linux::sys::volume()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

pub fn set_system_volume(level: f32) {
    #[cfg(windows)]
    win::volume::set(level);
    #[cfg(target_os = "linux")]
    linux::sys::set_volume(level);
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = level;
}

/// Equalizer capture: blocks forever, calling `emit` with bar levels while `wanted()` is true.
pub fn capture(
    wanted: impl Fn() -> bool,
    emit: impl FnMut([f32; crate::viz::BANDS]),
    log: impl FnMut(&str),
) {
    #[cfg(windows)]
    win::wasapi::capture(wanted, emit, log);
    #[cfg(target_os = "linux")]
    linux::audio::capture(wanted, emit, log);
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = (wanted, emit, log);
}

/// One recording of what the PC plays, for Identify: interleaved samples, channels, sample rate.
pub fn record(
    seconds: f32,
    cancelled: &dyn Fn() -> bool,
    level: impl FnMut(f32),
) -> Result<(Vec<f32>, usize, u32), String> {
    #[cfg(windows)]
    {
        win::wasapi::record(seconds, cancelled, level).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        linux::audio::record(seconds, cancelled, level)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (seconds, cancelled, level);
        Err("listening to the system audio is not available on this system".into())
    }
}
