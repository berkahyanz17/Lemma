//! Glue between the audio capture and the UI: runs the capture thread and forwards bar levels
//! as `viz://bands` events. The UI says when it is worth running (`set_viz`).

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, Manager};

use crate::shell::settings::Settings;

/// Set by the UI: the island is visible and something is playing.
static WANTED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn set_viz(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// Start the capture thread (Windows only; elsewhere the UI keeps its decorative animation).
pub fn start(app: &AppHandle) {
    #[cfg(windows)]
    {
        let app = app.clone();
        let _ = std::thread::Builder::new()
            .name("viz".into())
            .spawn(move || {
                crate::platform::win::wasapi::capture(
                    || WANTED.load(Ordering::Relaxed) && app.state::<Settings>().get().visualizer,
                    |bands| {
                        let _ = app.emit("viz://bands", bands);
                    },
                    |msg| crate::shell::crash::append(msg),
                );
            });
    }
    #[cfg(not(windows))]
    let _ = app;
}
