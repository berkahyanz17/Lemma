//! Crash diagnostics. The release build hides the console, so a panic on a worker thread
//! used to be invisible. This writes it to `%APPDATA%\lemma\crash.log` (std only).

pub fn append(text: &str) {
    crate::shell::log::write(crate::shell::log::Log::Crash, text);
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
