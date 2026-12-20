//! Global hotkeys (Windows): registers the combos from `hotkeys/mod.rs` and runs the matching action
//! when one is pressed, whichever app has focus. Read once at start; change `config.json` and
//! restart Lemma. Problems (a combo another app already owns, a typo) go to `hotkeys.log`.

use std::collections::HashMap;

use tauri::{AppHandle, Manager};

use crate::hotkeys::{self, Action};
use crate::lyrics::lrc::append_log;
use crate::shell::settings::Settings;

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            let log = crate::shell::paths::app_dir().map(|d| d.join("hotkeys.log"));
            let note = |msg: String| {
                if let Some(p) = &log {
                    append_log(p, &msg);
                }
            };
            let config = app.state::<Settings>().get();
            let (binds, problems) = hotkeys::bindings(&config.hotkeys);
            note(format!(
                "--- Lemma {} hotkeys ---",
                env!("CARGO_PKG_VERSION")
            ));
            for p in problems {
                note(p);
            }
            let mut by_id: HashMap<i32, Action> = HashMap::new();
            let mut registered = Vec::new();
            for (i, (action, combo, text)) in binds.into_iter().enumerate() {
                let id = i as i32 + 1;
                match crate::shell::win32::register_hotkey(id, combo.mods, combo.vk) {
                    Ok(()) => {
                        by_id.insert(id, action);
                        registered.push((action, combo, text));
                    }
                    Err(e) => note(format!(
                        "{}: {text} is not available (another app may use it): {e}",
                        action.key()
                    )),
                }
            }
            note(format!("{} hotkeys active", by_id.len()));
            // Only the keys Windows really gave us are shown in the tray and the button hints.
            let labels = hotkeys::labels(&registered);
            hotkeys::set_active(labels.clone());
            crate::shell::overlay::relabel(&app);
            let _ = tauri::Emitter::emit(&app, "hotkeys://changed", labels);
            if by_id.is_empty() {
                return;
            }
            while let Some(id) = crate::shell::win32::next_hotkey() {
                if let Some(action) = by_id.get(&id) {
                    // One bad action must not end hotkeys for the rest of the session.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        crate::shell::overlay::run_action(&app, *action)
                    }));
                    if result.is_err() {
                        note(format!("{} panicked; see crash.log", action.key()));
                    }
                }
            }
        });
    if spawned.is_err() {
        // No hotkeys is not worth failing the app over.
    }
}
