use tauri::Manager;

// One folder per feature, see CLAUDE.md "Layout" for what lives where.
mod cover;
mod download;
mod fingerprint;
mod fullscreen;
mod hotkeys;
mod identify;
mod library;
mod lyrics;
mod media;
mod shell;
mod sleep;
mod update;
mod viz;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    shell::crash::install();
    // A second copy would draw a second island on top of the first.
    let Some(_instance_lock) = shell::startup::single_instance() else {
        return;
    };
    tauri::Builder::default()
        .setup(|app| {
            app.manage(shell::settings::Settings::load());
            media::start(app.handle());
            viz::vizrun::start(app.handle());
            sleep::sleeprun::start(app.handle());
            shell::overlay::setup(app)?;
            // After the tray exists: hotkeys use its items.
            #[cfg(windows)]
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
            shell::overlay::tools_run,
            shell::overlay::action_run,
            shell::overlay::look_set,
            identify::identifyrun::identify_dismiss,
            shell::overlay::arrange_single,
            fingerprint::fingerprintrun::acoustid_key_set,
            fingerprint::fingerprintrun::acoustid_key_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the lemma app");
}
