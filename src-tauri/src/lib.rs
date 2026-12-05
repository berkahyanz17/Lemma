use tauri::Manager;

mod batch;
mod batchrun;
mod cover;
mod coverwork;
mod crash;
mod download;
mod downloadrun;
mod kind;
mod hotkeys;
#[cfg(windows)]
mod hotkeyrun;
mod library;
mod librarycmd;
mod lrc;
mod lyrics;
mod media;
mod model;
mod overlay;
mod paths;
mod schedule;
mod settings;
mod sha256;
mod startup;
mod subs;
mod subsrun;
mod updater;
mod updaterun;
mod viz;
mod vizrun;
#[cfg(windows)]
mod wasapi;
mod vlc;
mod ytdlp;

#[cfg(not(windows))]
mod demo;
#[cfg(windows)]
mod gsmtc;
#[cfg(windows)]
mod win32;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crash::install();
    // A second copy would draw a second island on top of the first.
    let Some(_instance_lock) = startup::single_instance() else {
        return;
    };
    tauri::Builder::default()
        .setup(|app| {
            app.manage(settings::Settings::load());
            media::start(app.handle());
            vizrun::start(app.handle());
            overlay::setup(app)?;
            // After the tray exists: hotkeys use its items.
            #[cfg(windows)]
            hotkeyrun::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            media::get_state,
            media::media_toggle,
            media::media_next,
            media::media_prev,
            media::media_seek,
            media::media_switch_source,
            media::vlc_link,
            media::vlc_port,
            media::vlc_save,
            librarycmd::library_get,
            librarycmd::library_set,
            librarycmd::pick_folder,
            lyrics::get_lyrics,
            coverwork::get_cover,
            crash::log_ui_error,
            overlay::get_settings,
            overlay::quit_app,
            overlay::volume_step,
            overlay::set_focusable,
            vizrun::set_viz,
            overlay::set_hit_rect,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the lemma app");
}
