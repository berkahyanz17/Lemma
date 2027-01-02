use tauri::Manager;

// One folder per feature, see CLAUDE.md "Layout" for what lives where.
mod background;
mod cover;
mod download;
mod fingerprint;
mod fullscreen;
mod hotkeys;
mod identify;
mod library;
mod lyrics;
mod media;
mod platform;
mod shell;
mod sleep;
mod update;
mod viz;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    shell::crash::install();
    // `lemma --hotkey N` (a GNOME shortcut on Linux): hand the key to the running copy and leave.
    if let Some(id) = shell::startup::hotkey_arg(std::env::args()) {
        shell::startup::forward_hotkey(id);
        return;
    }
    // Wayland gives normal windows no always-on-top or placement. KDE, Sway and Hyprland have
    // layer-shell for that (`platform/linux/layer.rs`); elsewhere (GNOME) run through XWayland,
    // where the overlay behaves like on X11. `GDK_BACKEND=x11` forces XWayland anywhere.
    #[cfg(target_os = "linux")]
    if std::env::var_os("GDK_BACKEND").is_none()
        && std::env::var_os("DISPLAY").is_some()
        && !platform::linux::layer::wants_native(
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        )
    {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    // WebKitGTK's DMA-BUF renderer crashes on some GPUs under GNOME (seen in a VMware guest:
    // the island stayed invisible). Set the variable yourself (e.g. to 0) to override.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
        && platform::linux::layer::is_gnome_wayland(
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        )
    {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    // A second copy would draw a second island on top of the first.
    let Some(_instance_lock) = shell::startup::single_instance() else {
        return;
    };
    shell::startup::serve(&_instance_lock, platform::push_hotkey);
    // Started by the login entry: the taskbar may not exist yet, so give the desktop a moment.
    let at_login = shell::startup::started_at_login(std::env::args());
    if at_login {
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
    tauri::Builder::default()
        .setup(move |app| {
            shell::startup::refresh_autostart();
            shell::startup::log(&format!(
                "Lemma {} started{}",
                env!("CARGO_PKG_VERSION"),
                if at_login { " at login (waited 8 s)" } else { "" }
            ));
            app.manage(shell::settings::Settings::load());
            media::start(app.handle());
            viz::vizrun::start(app.handle());
            sleep::sleeprun::start(app.handle());
            identify::indexrun::start(app.handle());
            background::bgrun::allow(app.handle());
            shell::overlay::setup(app)?;
            // After the tray exists: hotkeys use its items.
            #[cfg(any(windows, target_os = "linux"))]
            hotkeys::hotkeyrun::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            media::get_state,
            media::media_focus,
            media::media_toggle,
            media::media_next,
            media::media_prev,
            media::media_seek,
            media::media_shuffle,
            media::media_repeat,
            media::media_volume,
            media::media_switch_source,
            media::vlc_link,
            media::vlc_port,
            media::vlc_save,
            library::librarycmd::library_get,
            library::librarycmd::library_set,
            library::librarycmd::pick_folder,
            library::fixcmd::fix_info,
            library::fixcmd::fix_search,
            library::fixcmd::fix_pick,
            lyrics::get_lyrics,
            cover::coverwork::get_cover,
            shell::crash::log_ui_error,
            shell::overlay::get_settings,
            shell::overlay::steady_fade,
            shell::overlay::quit_app,
            hotkeys::commands::get_hotkeys,
            fullscreen::toggle_full_lyrics,
            fullscreen::close_full_lyrics,
            shell::overlay::volume_step,
            shell::overlay::volume_hint_done,
            shell::overlay::set_focusable,
            viz::vizrun::set_viz,
            shell::overlay::set_hit_rects,
            identify::identifyrun::identify_start,
            identify::identifyrun::identify_stop,
            identify::identifyrun::identify_state,
            identify::identifyrun::identify_download,
            identify::identifyrun::identify_dismiss,
            shell::overlay::arrange_single,
            fingerprint::fingerprintrun::acoustid_key_set,
            fingerprint::fingerprintrun::acoustid_key_save,
            identify::identifyrun::gemini_key_set,
            identify::identifyrun::gemini_key_save,
            shell::overlay::look_set,
            shell::overlay::action_run,
            shell::overlay::tools_run,
            background::bgrun::bg_pick,
            background::bgrun::bg_clear,
            background::bgrun::bg_set,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the lemma app");
}
