//! The full-screen lyrics view: a second, borderless window that covers the monitor the island is
//! on and shows the same page (`index.html#lyrics`, see `src/components/FullLyrics.tsx`). It exists
//! only while it is open, so it costs nothing while closed. Esc, the × button or the same hotkey close it.

use std::time::Duration;

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::lyrics::lrc::append_log;

/// Window label; also listed in `capabilities/default.json`.
pub const LABEL: &str = "lyrics";

/// Open the view, or close it if it is open (the hotkey and the island button do this).
///
/// Creating a window from the tray's or a command's own thread can deadlock on Windows, so the work
/// always runs on a thread of its own.
pub fn toggle(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("fullscreen-lyrics".into())
        .spawn(move || {
            if let Some(window) = app.get_webview_window(LABEL) {
                let _ = window.close();
            } else if let Err(e) = open(&app) {
                if let Some(dir) = crate::shell::paths::app_dir() {
                    append_log(
                        &dir.join("fullscreen.log"),
                        &format!("could not open the lyrics window: {e}"),
                    );
                }
            }
        });
}

fn open(app: &AppHandle) -> Result<(), String> {
    // Built hidden, then moved and made fullscreen on the island's monitor, then shown: no flash on
    // the wrong monitor, and no guessing at logical coordinates on mixed-DPI setups.
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#lyrics".into()))
        .title("Lemma lyrics")
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    if let Some(monitor) = crate::shell::overlay::target_monitor(app) {
        let _ = window.set_position(PhysicalPosition::new(
            monitor.position().x,
            monitor.position().y,
        ));
    }
    // A moment for the move to land, so fullscreen picks the right monitor.
    std::thread::sleep(Duration::from_millis(60));
    let _ = window.set_fullscreen(true);
    window.show().map_err(|e| e.to_string())?;
    let _ = window.set_focus();
    Ok(())
}

/// The island button and the page itself (Esc, ×) call these.
#[tauri::command]
pub fn toggle_full_lyrics(app: AppHandle) {
    toggle(&app);
}

#[tauri::command]
pub fn close_full_lyrics(app: AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.close();
    }
}
