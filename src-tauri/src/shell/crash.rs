//! Crash diagnostics. The release build hides the console, so a panic on a worker thread
//! used to be invisible. This writes it to `%APPDATA%\lemma\crash.log` (std only).

use std::io::Write;

pub fn append(text: &str) {
    let Some(dir) = crate::shell::paths::app_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("crash.log"))
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[unix {secs}] {text}");
    }
}

/// Log every panic (any thread) with its location and thread name, then keep the default behaviour.
pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        append(&format!(
            "panic in thread '{}': {info}",
            thread.name().unwrap_or("?")
        ));
        default(info);
    }));
}

/// Errors caught by the UI's error boundary.
#[tauri::command]
pub fn log_ui_error(message: String) {
    append(&format!("UI error: {message}"));
}
