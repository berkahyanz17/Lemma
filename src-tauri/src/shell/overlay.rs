//! Overlay window behaviour: pinned top-centre, click-through except over the
//! pill, hidden while a fullscreen app is running, hideable from the tray.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow, Wry,
};

use crate::hotkeys::Action;
use crate::library::batchrun::Job;
use crate::media::model::{Cmd, RETRY_EPOCH};
use crate::shell::hit::{self, Rect};
use crate::shell::settings::{self, Config, Settings, Theme};

/// Logical size of the transparent canvas: wide enough for the main pill and a small one on each
/// side. Keep in sync with `CANVAS` in src/lib/layout.ts.
const CANVAS_W: f64 = 860.0;
const CANVAS_H: f64 = 290.0;

/// Cursor check interval: fast when the cursor is near the pill, slow when it
/// is far away, slower still when there is nothing to hover (no media / hidden).
const ACTIVE_TICK: Duration = Duration::from_millis(16);
const FAR_TICK: Duration = Duration::from_millis(60);
const OFF_TICK: Duration = Duration::from_millis(250);
/// "Near" means within this many logical px of the pill's hit rectangle.
const NEAR_PX: f64 = 120.0;

const REPOSITION_EVERY: Duration = Duration::from_secs(2);
const FULLSCREEN_CHECK_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct OverlayState {
    /// One rectangle per pill, as the UI last reported them.
    hit: Mutex<Vec<Rect>>,
    user_hidden: AtomicBool,
    /// Click-through mode (mirrors the setting, so the watcher thread needn't lock the settings).
    click_through: AtomicBool,
    /// A text panel (VLC / library setup) is open and needs the mouse.
    panel_open: AtomicBool,
    /// Open file and folder windows: the island is hidden while there is one (Linux, Update 52).
    picking: AtomicUsize,
    /// When the quit hotkey was first pressed; a second press within `QUIT_CONFIRM` quits.
    quit_armed: Mutex<Option<Instant>>,
}

/// Keep the island out of the way while a file or folder window is open: it floats above normal
/// windows and would cover that one. Linux only; hold the returned value while the window is open.
pub(crate) fn out_of_the_way(app: &AppHandle) -> OutOfTheWay {
    if cfg!(target_os = "linux") {
        app.state::<OverlayState>().picking.fetch_add(1, Ordering::Relaxed);
    }
    OutOfTheWay(app.clone())
}

pub(crate) struct OutOfTheWay(AppHandle);

impl Drop for OutOfTheWay {
    fn drop(&mut self) {
        if cfg!(target_os = "linux") {
            self.0.state::<OverlayState>().picking.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Time to confirm the quit hotkey.
const QUIT_CONFIRM: Duration = Duration::from_secs(3);

/// Current settings, for a UI that mounted after the last change.
#[tauri::command]
pub fn get_settings(settings: State<'_, Settings>) -> Config {
    settings.get()
}

/// The wheel was turned over the island: the "Scroll to change volume" hint is not needed any more.
#[tauri::command]
pub fn volume_hint_done(app: AppHandle) {
    let settings = app.state::<Settings>();
    if settings.get().volume_hint_seen {
        return;
    }
    let config = settings.update(|c| c.volume_hint_seen = true);
    let _ = app.emit("settings://changed", config);
}

/// Mouse wheel over the island: change the system volume by `steps` notches.
#[tauri::command]
pub fn volume_step(steps: i32) {
    crate::platform::volume_keys(steps);
}

/// The overlay normally never takes focus, so clicking it can't steal it from a game or editor.
/// The VLC setup form needs the keyboard: it is made focusable while the form is open.
#[tauri::command]
pub fn set_focusable(window: WebviewWindow, state: State<'_, OverlayState>, on: bool) {
    state.panel_open.store(on, Ordering::Relaxed);
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        crate::platform::win::win32::set_focusable(hwnd.0 as isize, on);
    }
    #[cfg(target_os = "linux")]
    on_layer(window.app_handle(), move |w| {
        // Only a layer surface has a keyboard mode.
        if crate::platform::linux::layer::active() {
            crate::platform::linux::layer::set_keyboard(w, on)
        }
    });
    if on {
        let _ = window.set_focus();
    }
}

/// Run GTK work on the island's window, on the main thread, when it is a layer-shell surface.
#[cfg(target_os = "linux")]
fn on_layer(app: &AppHandle, work: impl FnOnce(&gtk::ApplicationWindow) + Send + 'static) {
    if !crate::platform::linux::layer::follows_pointer() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = app.run_on_main_thread(move || {
        if let Ok(w) = window.gtk_window() {
            work(&w);
        }
    });
}

/// Every way of quitting goes through here: put back what Lemma changed, then leave.
fn quit_now(app: &AppHandle) {
    crate::sleep::sleeprun::restore_now(app);
    crate::platform::release_hotkeys();
    app.exit(0)
}

/// The × button in the expanded view.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    quit_now(&app);
}

#[tauri::command]
pub fn set_hit_rects(state: State<'_, OverlayState>, rects: Vec<Rect>) {
    if let Ok(mut r) = state.hit.lock() {
        *r = rects;
    }
}

/// Ctrl+Alt+N with a single island: it moves Centre, Left, Right.
#[tauri::command]
pub fn arrange_single(app: AppHandle) {
    let c = apply(&app, |c| c.align = c.align.next_side());
    retext(&app, Action::Position, align_text(&c));
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    app.manage(OverlayState::default());
    app.state::<OverlayState>().click_through.store(
        app.state::<Settings>().get().click_through,
        Ordering::Relaxed,
    );

    let window = app
        .get_webview_window("main")
        .expect("main window missing from tauri.conf.json");

    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        crate::platform::win::win32::apply_overlay_styles(hwnd.0 as isize);
    }

    // Start fully click-through; the watcher thread opens it up over the pill.
    #[cfg(windows)]
    let _ = window.set_ignore_cursor_events(true);
    // Native Wayland: this has to happen before the window is first shown.
    #[cfg(target_os = "linux")]
    let layered = window
        .gtk_window()
        .is_ok_and(|w| crate::platform::linux::layer::init(&w, CANVAS_W as i32, CANVAS_H as i32));
    #[cfg(not(target_os = "linux"))]
    let layered = false;
    place(app.handle(), &window);
    let _ = window.show();
    // On Linux only after `show`: before it there is no GTK window yet and tao panics.
    // A layer surface gets its input area from the watcher instead.
    // GNOME: XWayland can't poll the pointer, so use the input area as a layer surface does.
    #[cfg(target_os = "linux")]
    let layered = layered
        || (crate::platform::linux::layer::is_gnome_wayland(
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        ) && window.gtk_window().is_ok_and(|w| {
            crate::platform::linux::layer::use_input_region(&w);
            true
        }));
    #[cfg(not(windows))]
    if !layered {
        let _ = window.set_ignore_cursor_events(true);
    }
    #[cfg(windows)]
    let _ = layered;

    crate::shell::startup::migrate_autostart();
    build_tray(app)?;
    spawn_watcher(app.handle().clone(), window);
    Ok(())
}

/// The monitor the island is on: the one chosen in the tray, else the primary one.
pub fn target_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    let window = app.get_webview_window("main")?;
    let config = app.state::<Settings>().get();
    let chosen = config.monitor.as_ref().and_then(|name| {
        window
            .available_monitors()
            .ok()?
            .into_iter()
            .find(|m| m.name().map(String::as_str) == Some(name.as_str()))
    });
    chosen.or_else(|| window.primary_monitor().ok().flatten())
}

/// Put the canvas on the top edge of the chosen monitor: centred, or flush with the left or right
/// edge (the UI keeps the pills a margin away from it).
fn place(app: &AppHandle, window: &WebviewWindow) {
    let config = app.state::<Settings>().get();
    // A layer surface is not moved: it is anchored to edges of an output.
    #[cfg(target_os = "linux")]
    if crate::platform::linux::layer::active() {
        let side = match config.align {
            settings::Align::Left => -1,
            settings::Align::Right => 1,
            _ => 0,
        };
        // Without a chosen monitor the compositor picks one.
        let origin = config
            .monitor
            .as_ref()
            .and_then(|_| target_monitor(app))
            .map(|m| (m.position().x, m.position().y));
        on_layer(app, move |w| {
            crate::platform::linux::layer::set_side(w, side);
            if let Some(origin) = origin {
                crate::platform::linux::layer::set_monitor(w, origin);
            }
        });
        return;
    }
    // The monitor chosen in the tray, or the primary one (also when the chosen one is unplugged).
    let chosen = config.monitor.as_ref().and_then(|name| {
        window
            .available_monitors()
            .ok()?
            .into_iter()
            .find(|m| m.name().map(String::as_str) == Some(name.as_str()))
    });
    let Some(monitor) = chosen.or_else(|| window.primary_monitor().ok().flatten()) else {
        return;
    };
    let scale = monitor.scale_factor();
    let width_px = (CANVAS_W * scale).round() as i32;
    let monitor_w = monitor.size().width as i32;
    let x = monitor.position().x + config.align.window_x(monitor_w, width_px);
    let y = monitor.position().y;

    let want_size = LogicalSize::new(CANVAS_W, CANVAS_H);
    let size_ok = window
        .inner_size()
        .map(|s| s.width as i32 == width_px && s.height as i32 == (CANVAS_H * scale).round() as i32)
        .unwrap_or(false);
    if !size_ok {
        let _ = window.set_size(want_size);
    }
    let pos_ok = window
        .outer_position()
        .map(|p| p.x == x && p.y == y)
        .unwrap_or(false);
    if !pos_ok {
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}

/// Cursor position in the window's logical coordinates.
///
/// On Windows this is plain Win32 calls. The Tauri equivalents (`outer_position`,
/// `scale_factor`, ...) each make a round trip to the UI thread, which is far too
/// expensive to do dozens of times a second.
#[cfg(windows)]
fn cursor_local(
    _app: &AppHandle,
    _window: &WebviewWindow,
    hwnd: Option<isize>,
) -> Option<(f64, f64)> {
    crate::platform::win::win32::cursor_in_window(hwnd?)
}

#[cfg(not(windows))]
fn cursor_local(
    app: &AppHandle,
    window: &WebviewWindow,
    _hwnd: Option<isize>,
) -> Option<(f64, f64)> {
    let cursor = app.cursor_position().ok()?;
    let origin = window.outer_position().ok()?;
    let scale = window.scale_factor().ok()?;
    Some((
        (cursor.x - origin.x as f64) / scale,
        (cursor.y - origin.y as f64) / scale,
    ))
}

fn spawn_watcher(app: AppHandle, window: WebviewWindow) {
    #[cfg(windows)]
    let hwnd = window.hwnd().ok().map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let hwnd: Option<isize> = None;

    std::thread::Builder::new()
        .name("overlay".into())
        .spawn(move || {
            let mut ignoring = true;
            let mut was_over = false;
            #[cfg(target_os = "linux")]
            let mut dimmed = false; // click-through, pointer on an island
            #[cfg(target_os = "linux")]
            let mut was_dimmed = false;
            let mut visible = true;
            let mut fullscreen = false;
            #[cfg(target_os = "linux")]
            let mut input: Option<Vec<(i32, i32, i32, i32)>> = None;
            let mut last_place = Instant::now();
            let mut last_fs = Instant::now()
                .checked_sub(FULLSCREEN_CHECK_EVERY)
                .unwrap_or_else(Instant::now);

            loop {
                let state = app.state::<OverlayState>();
                let mut pause = FAR_TICK;

                if last_place.elapsed() >= REPOSITION_EVERY {
                    last_place = Instant::now();
                    place(&app, &window); // handles monitor / DPI / resolution changes
                }

                if last_fs.elapsed() >= FULLSCREEN_CHECK_EVERY {
                    last_fs = Instant::now();
                    fullscreen = crate::platform::fullscreen_app_running();
                }

                let want_visible = !fullscreen
                    && !state.user_hidden.load(Ordering::Relaxed)
                    && state.picking.load(Ordering::Relaxed) == 0;
                if want_visible != visible {
                    visible = want_visible;
                    let _ = if visible {
                        window.show()
                    } else {
                        window.hide()
                    };
                    // A surface that comes back needs its input area again.
                    #[cfg(target_os = "linux")]
                    {
                        input = None;
                        dimmed = false;
                        crate::platform::linux::layer::forget_pointer();
                    }
                }

                #[cfg(target_os = "linux")]
                if visible && crate::platform::linux::layer::follows_pointer() {
                    use crate::platform::linux::layer;
                    let hit = state.hit.lock().map(|r| r.clone()).unwrap_or_default();
                    let panel_open = state.panel_open.load(Ordering::Relaxed);
                    let click_through = state.click_through.load(Ordering::Relaxed) && !panel_open;
                    // Click-through: the pointer arriving on an island fades it and lets clicks pass;
                    // arriving around it (the input area is then everything else) ends that.
                    let islands = layer::input_area(
                        &hit,
                        false,
                        panel_open,
                        (CANVAS_W as i32, CANVAS_H as i32),
                    );
                    if !click_through || islands.is_empty() {
                        dimmed = false;
                    } else if layer::over() {
                        dimmed = !dimmed;
                        layer::forget_pointer(); // only a new arrival counts
                    }
                    let area = if dimmed {
                        layer::around(&islands, (CANVAS_W as i32, CANVAS_H as i32))
                    } else {
                        islands
                    };
                    if input.as_ref() != Some(&area) {
                        input = Some(area.clone());
                        on_layer(&app, move |w| layer::set_input(w, &area));
                    }
                    if (layer::over() && !click_through) != was_over {
                        was_over = !was_over;
                        let _ = app.emit("lemma://over", was_over);
                    }
                    if dimmed != was_dimmed {
                        was_dimmed = !was_dimmed;
                        let _ = app.emit("lemma://dim", was_dimmed);
                        if !layer::active() {
                            on_layer(&app, move |w| {
                                layer::look_again(w, CANVAS_W as i32, CANVAS_H as i32, dimmed)
                            });
                        }
                    }
                    let busy = was_over || was_dimmed;
                    std::thread::sleep(if busy { ACTIVE_TICK } else { FAR_TICK });
                    continue;
                }

                if visible {
                    // Click-through everywhere except over the pill.
                    let hit = state.hit.lock().map(|r| r.clone()).unwrap_or_default();
                    if hit::is_empty(&hit) {
                        pause = OFF_TICK; // nothing to hover
                    }
                    if let Some((lx, ly)) = cursor_local(&app, &window, hwnd) {
                        let over_pill = hit::any_contains(&hit, lx, ly);
                        let want = crate::media::model::ignore_mouse(
                            state.click_through.load(Ordering::Relaxed),
                            state.panel_open.load(Ordering::Relaxed),
                            over_pill,
                        );
                        if want != ignoring {
                            ignoring = want;
                            let _ = window.set_ignore_cursor_events(ignoring);
                        }
                        // The webview can't see the cursor while click-through, so it gets
                        // hover state from here (also in click-through mode, where it only fades).
                        if over_pill != was_over {
                            was_over = over_pill;
                            let _ = app.emit("lemma://over", over_pill);
                        }
                        if hit::any_near(&hit, lx, ly, NEAR_PX) {
                            pause = ACTIVE_TICK;
                        }
                    }
                } else {
                    pause = OFF_TICK;
                }

                std::thread::sleep(pause);
            }
        })
        .expect("failed to spawn overlay thread");
}

const OFFSET_STEP_MS: i64 = 250;

/// Apply a settings change: save it, tell the UI, move the window if needed.
pub(crate) fn apply(app: &AppHandle, change: impl FnOnce(&mut Config)) -> Config {
    let config = app.state::<Settings>().update(change);
    app.state::<OverlayState>()
        .click_through
        .store(config.click_through, Ordering::Relaxed);
    let _ = app.emit("settings://changed", config.clone());
    if let Some(window) = app.get_webview_window("main") {
        place(app, &window);
    }
    config
}

fn align_text(config: &Config) -> String {
    format!("Layout: {} (click to switch)", config.align.label())
}

/// Put a lyric timing in place for every window (a song came on with its own saved timing).
pub fn set_offset(app: &AppHandle, ms: i64) {
    let c = apply(app, |c| c.lyrics_offset_ms = ms);
    retext(app, Action::ResetTiming, offset_text(c.lyrics_offset_ms));
}

fn offset_text(ms: i64) -> String {
    format!("Reset timing (now {ms:+} ms)")
}

/// Names of the connected monitors (system order) and of the primary one.
fn monitors(app: &AppHandle) -> (Vec<String>, Option<String>) {
    let Some(window) = app.get_webview_window("main") else {
        return (Vec::new(), None);
    };
    let names = window
        .available_monitors()
        .map(|all| all.iter().filter_map(|m| m.name().cloned()).collect())
        .unwrap_or_default();
    let primary = window
        .primary_monitor()
        .ok()
        .flatten()
        .and_then(|m| m.name().cloned());
    (names, primary)
}

/// "Monitor: 2 of 3" for the cycle item.
fn monitor_text(app: &AppHandle, config: &Config) -> String {
    let (names, primary) = monitors(app);
    let current = config.monitor.clone().or(primary);
    let at = current
        .and_then(|c| names.iter().position(|n| *n == c))
        .unwrap_or(0);
    format!(
        "Monitor: {} of {} (click to switch)",
        at + 1,
        names.len().max(1)
    )
}

/// Tray check marks that a hotkey can change.
pub struct TrayHandles {
    click_through: CheckMenuItem<Wry>,
    downloads: CheckMenuItem<Wry>,
    clock: CheckMenuItem<Wry>,
    up_next: CheckMenuItem<Wry>,
    viz: CheckMenuItem<Wry>,
    queue: CheckMenuItem<Wry>,
    identify: CheckMenuItem<Wry>,
    lyrics: CheckMenuItem<Wry>,
    covers: CheckMenuItem<Wry>,
    themes: Vec<(Theme, CheckMenuItem<Wry>)>,
}

/// Put the check mark on the theme in use.
fn mark_theme(tray: &TrayHandles, current: Theme) {
    for (theme, item) in &tray.themes {
        let _ = item.set_checked(*theme == current);
    }
}

enum Row {
    Plain(MenuItem<Wry>),
    Check(CheckMenuItem<Wry>),
}

/// A tray row that shows its hotkey at the right ("text<TAB>Ctrl+Alt+X").
struct Keyed {
    action: Action,
    base: Mutex<String>,
    row: Row,
}

impl Keyed {
    fn refresh(&self) {
        let Ok(base) = self.base.lock() else { return };
        let text = labelled(&base, self.action);
        match &self.row {
            Row::Plain(item) => {
                let _ = item.set_text(text);
            }
            Row::Check(item) => {
                let _ = item.set_text(text);
            }
        }
    }
}

/// All rows that show a hotkey, so they can be relabelled once Windows says which keys are active.
pub struct KeyedItems(Vec<Keyed>);

/// The row text with the active hotkey of `action` after a tab; plain text if it has none.
fn labelled(base: &str, action: Action) -> String {
    match crate::hotkeys::active().get(action.key()) {
        Some(key) => format!("{base}\t{key}"),
        None => base.to_string(),
    }
}

/// Change the base text of a row (a count or a name changed) and keep its hotkey label.
fn retext(app: &AppHandle, action: Action, base: String) {
    let Some(items) = app.try_state::<KeyedItems>() else {
        return;
    };
    if let Some(k) = items.0.iter().find(|k| k.action == action) {
        if let Ok(mut b) = k.base.lock() {
            *b = base;
        }
        k.refresh();
    }
}

/// Redraw every hotkey label (after the hotkeys were registered).
pub fn relabel(app: &AppHandle) {
    if let Some(items) = app.try_state::<KeyedItems>() {
        for k in &items.0 {
            k.refresh();
        }
    }
}

/// Make sure the island is on screen (the tray's Identify song works while it is hidden).
pub fn wake(app: &AppHandle) {
    app.state::<OverlayState>()
        .user_hidden
        .store(false, Ordering::Relaxed);
}

/// Show a short message on the island (the UI shows it for a few seconds), even if it was hidden.
pub fn flash(app: &AppHandle, title: &str, detail: &str) {
    flash_for(app, title, detail, None);
}

/// Like `flash`, but stays only `ms` milliseconds (the usual message stays 6 s).
pub fn flash_for(app: &AppHandle, title: &str, detail: &str, ms: Option<u32>) {
    app.state::<OverlayState>()
        .user_hidden
        .store(false, Ordering::Relaxed);
    let _ = app.emit(
        "lemma://message",
        serde_json::json!({ "title": title, "detail": detail, "ms": ms }),
    );
}

/// The Look island: change one appearance setting (the same as its tray row, which is kept in step).
/// `key` is the config key; `value` a bool, or the theme name.
#[tauri::command]
pub fn look_set(app: AppHandle, key: String, value: serde_json::Value) {
    let tray = app.state::<TrayHandles>();
    let on = value.as_bool();
    match (key.as_str(), on) {
        ("clock", Some(b)) => {
            let c = apply(&app, |c| c.clock = b);
            let _ = tray.clock.set_checked(c.clock);
        }
        ("upNext", Some(b)) => {
            let c = apply(&app, |c| c.up_next = b);
            let _ = tray.up_next.set_checked(c.up_next);
        }
        ("visualizer", Some(b)) => {
            let c = apply(&app, |c| c.visualizer = b);
            let _ = tray.viz.set_checked(c.visualizer);
        }
        ("identifyIsland", Some(b)) => {
            let c = apply(&app, |c| c.identify_island = b);
            let _ = tray.identify.set_checked(c.identify_island);
        }
        ("queueIsland", Some(b)) => {
            let c = apply(&app, |c| c.queue_island = b);
            let _ = tray.queue.set_checked(c.queue_island);
        }
        ("lyrics", Some(b)) => {
            let c = apply(&app, |c| c.lyrics = b);
            let _ = tray.lyrics.set_checked(c.lyrics);
        }
        ("covers", Some(b)) => {
            let c = apply(&app, |c| c.covers = b);
            let _ = tray.covers.set_checked(c.covers);
        }
        ("coverMode", None) => {
            // "next" steps through original, flower, none; a name sets it.
            let text = value.as_str().unwrap_or("");
            let current = app.state::<Settings>().get().cover_mode;
            let mode = if text == "next" {
                Some(current.next())
            } else {
                settings::CoverMode::parse(text)
            };
            if let Some(m) = mode {
                apply(&app, |c| c.cover_mode = m);
            }
        }
        ("theme", None) => {
            if let Some(t) = value.as_str().and_then(Theme::parse) {
                let c = apply(&app, |c| c.theme = t);
                mark_theme(&tray, c.theme);
            }
        }
        _ => {}
    }
}

/// A Tools island button that is the same as a hotkey: runs that action (by its key in config.json).
#[tauri::command]
pub fn action_run(app: AppHandle, key: String) {
    if let Some(action) = Action::ALL.iter().copied().find(|a| a.key() == key) {
        run_action(&app, action);
    }
}

/// Tools > "Playlist from folder": choose a folder, add its songs to VLC's playlist (the first one
/// plays when nothing was playing). Runs on its own thread: the folder dialog blocks.
fn playlist_from_folder(app: &AppHandle) {
    use crate::library::playlist;
    use crate::shell::log::{write, Log};
    let away = out_of_the_way(app);
    let picked = crate::shell::startup::pick_folder();
    drop(away);
    let Some(dir) = picked else {
        return;
    };
    let songs = playlist::scan(&dir, 3000);
    if songs.is_empty() {
        flash(app, "No songs found", &dir.to_string_lossy());
        return;
    }
    flash(app, "Adding to VLC...", &format!("{} songs", songs.len()));
    let start = !app.state::<crate::media::MediaHandle>().playing();
    let r = playlist::add(&crate::media::vlc::Config::load(), &songs, start);
    write(
        Log::Lyrics,
        &format!(
            "playlist from {}: {} added, {} failed{}",
            dir.display(),
            r.added,
            r.failed,
            if r.gave_up { " (VLC stopped answering)" } else { "" }
        ),
    );
    if r.gave_up {
        flash(app, "VLC isn't answering", "Check VLC setup");
    } else {
        flash(app, "Added to VLC", &format!("{} songs", r.added));
    }
}

/// The Tools island's buttons that have no hotkey action behind them.
#[tauri::command]
pub fn tools_run(app: AppHandle, id: String) {
    match id.as_str() {
        "name-file" => crate::fingerprint::fingerprintrun::name_current(&app),
        "speed-up" | "speed-down" => {
            let up = id == "speed-up";
            let media = app.state::<crate::media::MediaHandle>();
            let (rate, can, name) = media.speed_info();
            let player = crate::media::model::player_name(&name);
            if !can {
                // Browsers (YouTube...) and most apps don't take a speed change from outside.
                flash_for(&app, "Speed can't be changed", &format!("{player} doesn't allow it"), Some(2500));
                return;
            }
            let next = if up {
                crate::media::model::next_speed(rate)
            } else {
                crate::media::model::prev_speed(rate)
            };
            media.send(crate::media::model::Cmd::Speed(next));
            // Say what really happened: look again once the player has had time to answer.
            let _ = std::thread::Builder::new().name("speed-check".into()).spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(900));
                let (now, _, _) = app.state::<crate::media::MediaHandle>().speed_info();
                if (now - next).abs() < 0.01 {
                    flash_for(&app, "Speed", &format!("{next}x"), Some(1200));
                } else {
                    flash_for(&app, "Speed unchanged", &format!("{player} ignored it"), Some(2500));
                }
            });
        }
        "playlist" => {
            let _ = std::thread::Builder::new()
                .name("playlist".into())
                .spawn(move || playlist_from_folder(&app));
        }
        "update" => crate::update::updaterun::click_from_ui(&app),
        "save-now" => {
            let Some(song) = app.state::<crate::media::MediaHandle>().current_song() else {
                flash(&app, "Nothing to save", "Play a song first");
                return;
            };
            flash(&app, "Saving...", &song.title);
            let _ = std::thread::Builder::new()
                .name("tools-save".into())
                .spawn(move || {
                    let note = |msg: String| {
                        crate::shell::log::write(crate::shell::log::Log::Downloads, &msg);
                    };
                    crate::download::downloadrun::save_song(&app, &song, &note);
                });
        }
        _ => {}
    }
}

/// Do what a tray item or a hotkey asks. One place, so both behave the same.
pub fn run_action(app: &AppHandle, action: Action) {
    // Every action (hotkey or tray row) tells the UI: a running game pauses on it.
    let _ = app.emit("lemma://hotkey", "any");
    let tray = app.state::<TrayHandles>();
    // Move by a step; the clamp lives in `Settings::update`.
    let nudge = |delta: i64| {
        let c = apply(app, |c| c.lyrics_offset_ms += delta);
        retext(app, Action::ResetTiming, offset_text(c.lyrics_offset_ms));
        crate::library::offsetrun::save(app, c.lyrics_offset_ms);
    };
    match action {
        Action::ShowHide => {
            let state = app.state::<OverlayState>();
            let hidden = state.user_hidden.load(Ordering::Relaxed);
            state.user_hidden.store(!hidden, Ordering::Relaxed);
        }
        // Pin and the lyrics button live in the UI (remembered there), so the UI does these.
        Action::Pin => {
            let _ = app.emit("lemma://hotkey", "pin");
        }
        Action::Lyrics => {
            let _ = app.emit("lemma://hotkey", "lyrics");
        }
        Action::ClickThrough => {
            let want = !app.state::<Settings>().get().click_through;
            let c = apply(app, |c| c.click_through = want);
            let _ = tray.click_through.set_checked(c.click_through);
        }
        Action::Earlier => nudge(-OFFSET_STEP_MS),
        Action::Later => nudge(OFFSET_STEP_MS),
        Action::ResetTiming => {
            let c = apply(app, |c| c.lyrics_offset_ms = 0);
            retext(app, Action::ResetTiming, offset_text(c.lyrics_offset_ms));
            crate::library::offsetrun::save(app, 0);
        }
        Action::Monitor => {
            let (names, primary) = monitors(app);
            let current = app.state::<Settings>().get().monitor.or(primary.clone());
            if let Some(next) = settings::next_monitor(&names, current.as_deref()) {
                // The primary monitor is stored as "no choice", so it stays primary if that changes.
                let stored = if Some(&next) == primary.as_ref() {
                    None
                } else {
                    Some(next)
                };
                let c = apply(app, |c| c.monitor = stored);
                retext(app, Action::Monitor, monitor_text(app, &c));
            }
        }
        Action::Position => {
            let c = apply(app, |c| c.align = c.align.next());
            retext(app, Action::Position, align_text(&c));
        }
        // The arrangement lives in the UI (remembered there); it moves a single island itself via `arrange_single`.
        Action::Arrange => {
            app.state::<OverlayState>()
                .user_hidden
                .store(false, Ordering::Relaxed);
            let _ = app.emit("lemma://hotkey", "arrange");
        }
        // Both island toggles in one key: both, identify only, queue only, neither.
        Action::Islands => {
            let now = app.state::<Settings>().get();
            let (queue, identify) = settings::islands_next(now.queue_island, now.identify_island);
            let c = apply(app, |c| {
                c.queue_island = queue;
                c.identify_island = identify;
            });
            let _ = tray.queue.set_checked(c.queue_island);
            let _ = tray.identify.set_checked(c.identify_island);
        }
        Action::SaveSongs => {
            let want = !app.state::<Settings>().get().downloads;
            let root = app.state::<Settings>().get().library_root;
            if want && crate::library::downloaded_dir(root.as_deref()).is_none() {
                // Saving songs needs a library folder: ask for one instead.
                let _ = tray.downloads.set_checked(false);
                app.state::<OverlayState>()
                    .user_hidden
                    .store(false, Ordering::Relaxed);
                let _ = app.emit("lemma://setup", "library");
            } else {
                let c = apply(app, |c| c.downloads = want);
                let _ = tray.downloads.set_checked(c.downloads);
                if !c.downloads {
                    crate::download::downloadrun::cancel();
                }
            }
        }
        // Lyrics and cover, for VLC and for Spotify / YouTube Music alike.
        Action::Retry => {
            RETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        }
        // Playback: the same commands the island's buttons send.
        Action::PlayPause => app.state::<crate::media::MediaHandle>().send(Cmd::Toggle),
        Action::Prev => app.state::<crate::media::MediaHandle>().send(Cmd::Prev),
        Action::Next => app.state::<crate::media::MediaHandle>().send(Cmd::Next),
        Action::FullLyrics => crate::fullscreen::toggle(app),
        // Volume: VLC's own volume while VLC is the player (5% a step), else the Windows volume keys.
        Action::VolumeUp | Action::VolumeDown => {
            let steps = if action == Action::VolumeUp { 1 } else { -1 };
            let handle = app.state::<crate::media::MediaHandle>();
            let (source, volume) = handle.app_and_volume();
            if source == "VLC" {
                handle.send(Cmd::Volume(steps));
                let now = (i32::from(volume) + steps * 5).clamp(0, 200);
                flash_for(app, "VLC volume", &format!("{now}%"), Some(1200));
            } else {
                volume_step(steps);
            }
        }
        // VLC only; the other players ignore these two.
        Action::Shuffle => app.state::<crate::media::MediaHandle>().send(Cmd::Shuffle),
        Action::Sleep => crate::sleep::sleeprun::cycle(app),
        Action::Stop => app.state::<crate::media::MediaHandle>().send(Cmd::Stop),
        Action::Repeat => app.state::<crate::media::MediaHandle>().send(Cmd::Repeat),
        Action::Theme => {
            let c = apply(app, |c| c.theme = c.theme.next());
            mark_theme(&tray, c.theme);
        }
        // Press twice: the first press asks on the island, the second (within 3 s) quits.
        Action::Quit => {
            let state = app.state::<OverlayState>();
            let confirmed = state
                .quit_armed
                .lock()
                .map(|mut armed| {
                    let again = armed.is_some_and(|t| t.elapsed() < QUIT_CONFIRM);
                    *armed = if again { None } else { Some(Instant::now()) };
                    again
                })
                .unwrap_or(true);
            if confirmed {
                quit_now(app);
            } else {
                state.user_hidden.store(false, Ordering::Relaxed);
                let _ = app.emit("lemma://hotkey", "quit-armed");
            }
        }
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let handle = app.handle().clone();
    let config = app.state::<Settings>().get();
    // Labels show right away from the configured keys; they are narrowed once Windows has answered.
    let (binds, _) = crate::hotkeys::bindings(&config.hotkeys);
    crate::hotkeys::set_active(crate::hotkeys::labels(&binds));

    let mut keyed: Vec<Keyed> = Vec::new();
    // A plain row; with an action it also shows that action's hotkey.
    let mut plain =
        |id: &str, text: String, action: Option<Action>| -> tauri::Result<MenuItem<Wry>> {
            let shown = action.map_or(text.clone(), |a| labelled(&text, a));
            let item = MenuItem::with_id(app, id, shown, true, None::<&str>)?;
            if let Some(action) = action {
                keyed.push(Keyed {
                    action,
                    base: Mutex::new(text),
                    row: Row::Plain(item.clone()),
                });
            }
            Ok(item)
        };

    let toggle = plain("toggle", "Show / hide Lemma".into(), Some(Action::ShowHide))?;
    // Top level, so it works while the island is hidden.
    let identify_song = plain("identify-song", "Identify song".into(), None)?;
    // Appearance
    // Control
    let stop = plain("stop", "Stop (VLC)".into(), Some(Action::Stop))?;
    // Lyrics timing
    // Lyrics and covers
    let fetch_lyrics = plain("batch-lyrics", Job::Lyrics.idle_text().into(), None)?;
    let fetch_covers = plain("batch-covers", Job::Covers.idle_text().into(), None)?;
    // Music library
    let library_folder = plain("library-folder", "Library folder...".into(), None)?;
    let vlc_setup = plain("vlc-setup", "VLC setup...".into(), None)?;
    let identify_setup = plain("identify-setup", "Identify setup...".into(), None)?;
    // System
    let logs = plain("logs", "Open logs folder".into(), None)?;
    let quit = plain("quit", "Quit".into(), Some(Action::Quit))?;
    // Theme
    drop(plain);

    let mut check = |id: &str,
                     text: &str,
                     enabled: bool,
                     on: bool,
                     action: Option<Action>|
     -> tauri::Result<CheckMenuItem<Wry>> {
        let shown = action.map_or(text.to_string(), |a| labelled(text, a));
        let item = CheckMenuItem::with_id(app, id, shown, enabled, on, None::<&str>)?;
        if let Some(action) = action {
            keyed.push(Keyed {
                action,
                base: Mutex::new(text.to_string()),
                row: Row::Check(item.clone()),
            });
        }
        Ok(item)
    };
    let clock = check("clock", "Clock in the small island", true, config.clock, None)?;
    let queue = check(
        "queue-island",
        "Look island",
        true,
        config.queue_island,
        Some(Action::Islands),
    )?;
    let identify_island = check(
        "identify-island",
        "Tools island",
        true,
        config.identify_island,
        Some(Action::Islands),
    )?;
    let up_next = check("up-next", "Show Up next (VLC)", true, config.up_next, None)?;
    let theme_items = Theme::ALL
        .iter()
        .map(|t| {
            Ok((
                *t,
                check(
                    &format!("theme-{}", t.key()),
                    t.label(),
                    true,
                    config.theme == *t,
                    None,
                )?,
            ))
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let click_through = check(
        "click-through",
        "Click-through (fades when hovered)",
        true,
        config.click_through,
        Some(Action::ClickThrough),
    )?;
    let viz = check(
        "viz",
        "Live equalizer",
        cfg!(windows),
        config.visualizer,
        None,
    )?;
    let lyrics = check("lyrics", "Fetch lyrics", true, config.lyrics, None)?;
    let covers = check("covers", "Fetch cover art", true, config.covers, None)?;
    let downloads = check(
        "downloads",
        "Save playing Spotify / YouTube Music songs",
        true,
        config.downloads,
        Some(Action::SaveSongs),
    )?;
    let autostart = check(
        "autostart",
        if cfg!(windows) { "Start with Windows" } else { "Start at login" },
        cfg!(any(windows, target_os = "linux")),
        crate::shell::startup::autostart_enabled(),
        None,
    )?;
    drop(check);

    let update = MenuItem::with_id(
        app,
        "update",
        crate::update::updaterun::CHECK_TEXT,
        true,
        None::<&str>,
    )?;
    crate::update::updaterun::start(&handle, update.clone());

    // One level of groups, no nesting. Order: Lemma (Look island, Click-through, Stop), Lyrics and covers, Music library,
    // System. Rows that have both an island button and a hotkey are not here (Update 33).
    let controls = Submenu::with_items(app, "Lemma", true, &[&queue, &click_through, &stop])?;
    let lyrics_covers = Submenu::with_items(
        app,
        "Lyrics and covers",
        true,
        &[&lyrics, &covers, &fetch_lyrics, &fetch_covers],
    )?;
    let music = Submenu::with_items(
        app,
        "Music library",
        true,
        &[&library_folder, &vlc_setup, &identify_setup],
    )?;
    let system = Submenu::with_items(app, "System", true, &[&autostart, &update, &logs])?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle,
            &identify_song,
            &PredefinedMenuItem::separator(app)?,
            &controls,
            &lyrics_covers,
            &music,
            &system,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    app.manage(KeyedItems(keyed));
    app.manage(TrayHandles {
        click_through: click_through.clone(),
        downloads: downloads.clone(),
        clock: clock.clone(),
        up_next: up_next.clone(),
        viz: viz.clone(),
        queue: queue.clone(),
        identify: identify_island.clone(),
        lyrics: lyrics.clone(),
        covers: covers.clone(),
        themes: theme_items,
    });

    let mut tray = TrayIconBuilder::with_id(crate::library::batchrun::TRAY_ID)
        .tooltip("Lemma")
        .menu(&menu)
        .on_menu_event(move |app, event| {
            match event.id.as_ref() {
                "toggle" => run_action(app, Action::ShowHide),
                "lyrics" => {
                    let want = !app.state::<Settings>().get().lyrics;
                    let c = apply(app, |c| c.lyrics = want);
                    let _ = lyrics.set_checked(c.lyrics);
                }
                "covers" => {
                    let want = !app.state::<Settings>().get().covers;
                    let c = apply(app, |c| c.covers = want);
                    let _ = covers.set_checked(c.covers);
                }
                "viz" => {
                    let want = !app.state::<Settings>().get().visualizer;
                    let c = apply(app, |c| c.visualizer = want);
                    let _ = viz.set_checked(c.visualizer);
                }
                "downloads" => run_action(app, Action::SaveSongs),
                "clock" => {
                    let want = !app.state::<Settings>().get().clock;
                    let c = apply(app, |c| c.clock = want);
                    let _ = clock.set_checked(c.clock);
                }
                "up-next" => {
                    let want = !app.state::<Settings>().get().up_next;
                    let c = apply(app, |c| c.up_next = want);
                    let _ = up_next.set_checked(c.up_next);
                }
                "queue-island" => {
                    let want = !app.state::<Settings>().get().queue_island;
                    let c = apply(app, |c| c.queue_island = want);
                    let _ = app.state::<TrayHandles>().queue.set_checked(c.queue_island);
                }
                "identify-island" => {
                    let want = !app.state::<Settings>().get().identify_island;
                    let c = apply(app, |c| c.identify_island = want);
                    let _ = app
                        .state::<TrayHandles>()
                        .identify
                        .set_checked(c.identify_island);
                }
                "identify-song" => crate::identify::identifyrun::start(app, false),
                "click-through" => run_action(app, Action::ClickThrough),
                id if id.starts_with("theme-") => {
                    if let Some(t) = Theme::parse(&id["theme-".len()..]) {
                        let c = apply(app, |c| c.theme = t);
                        mark_theme(&app.state::<TrayHandles>(), c.theme);
                    }
                }
                "stop" => run_action(app, Action::Stop),
                "batch-lyrics" => {
                    crate::library::batchrun::toggle(
                        app,
                        Job::Lyrics,
                        fetch_lyrics.clone(),
                        fetch_covers.clone(),
                    );
                }
                "batch-covers" => {
                    crate::library::batchrun::toggle(
                        app,
                        Job::Covers,
                        fetch_covers.clone(),
                        fetch_lyrics.clone(),
                    );
                }
                "vlc-setup" | "library-folder" | "identify-setup" => {
                    // Make sure the island is on screen, then ask the UI to open the form.
                    app.state::<OverlayState>()
                        .user_hidden
                        .store(false, Ordering::Relaxed);
                    let kind = match event.id.as_ref() {
                        "vlc-setup" => "vlc",
                        "identify-setup" => "identify",
                        _ => "library",
                    };
                    let _ = app.emit("lemma://setup", kind);
                }
                "update" => crate::update::updaterun::click(app, update.clone()),
                "autostart" => {
                    let want = !crate::shell::startup::autostart_enabled();
                    crate::shell::startup::set_autostart(want);
                    // Show what is really in the registry, even if the change failed.
                    let _ = autostart.set_checked(crate::shell::startup::autostart_enabled());
                }
                "logs" => {
                    if let Some(dir) = crate::shell::paths::app_dir() {
                        crate::shell::startup::open_folder(&dir);
                    }
                }
                "quit" => quit_now(app),
                _ => {}
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
