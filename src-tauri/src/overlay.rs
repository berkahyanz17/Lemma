//! Overlay window behaviour: pinned top-centre, click-through except over the
//! pill, hidden while a fullscreen app is running, hideable from the tray.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow, Wry};

use crate::batchrun::Job;
use crate::hotkeys::Action;
use crate::model::{Cmd, RETRY_EPOCH};
use crate::settings::{self, Align, Config, Settings};

/// Logical size of the transparent canvas. Keep in sync with `CANVAS` in src/layout.ts.
const CANVAS_W: f64 = 480.0;
const CANVAS_H: f64 = 270.0;
/// Widest pill (the expanded view), and the gap kept to the screen edge when aligned left or right.
/// Keep PILL_MAX_W in sync with `SIZE.expanded.w` in src/layout.ts.
const PILL_MAX_W: f64 = 420.0;
const EDGE_MARGIN: f64 = 16.0;

/// Cursor check interval: fast when the cursor is near the pill, slow when it
/// is far away, slower still when there is nothing to hover (no media / hidden).
const ACTIVE_TICK: Duration = Duration::from_millis(16);
const FAR_TICK: Duration = Duration::from_millis(60);
const OFF_TICK: Duration = Duration::from_millis(250);
/// "Near" means within this many logical px of the pill's hit rectangle.
const NEAR_PX: f64 = 120.0;

const REPOSITION_EVERY: Duration = Duration::from_secs(2);
const FULLSCREEN_CHECK_EVERY: Duration = Duration::from_secs(1);

/// Region of the window (logical px) that should receive mouse input.
#[derive(Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(&self, px: f64, py: f64) -> bool {
        self.near(px, py, 0.0)
    }

    /// Inside the rectangle grown by `margin` on every side. An empty rect is never near.
    fn near(&self, px: f64, py: f64, margin: f64) -> bool {
        self.w > 0.0
            && px >= self.x - margin
            && px <= self.x + self.w + margin
            && py >= self.y - margin
            && py <= self.y + self.h + margin
    }
}

#[derive(Default)]
pub struct OverlayState {
    hit: Mutex<Rect>,
    user_hidden: AtomicBool,
    /// Click-through mode (mirrors the setting, so the watcher thread needn't lock the settings).
    click_through: AtomicBool,
    /// A text panel (VLC / library setup) is open and needs the mouse.
    panel_open: AtomicBool,
}

/// Current settings, for a UI that mounted after the last change.
#[tauri::command]
pub fn get_settings(settings: State<'_, Settings>) -> Config {
    settings.get()
}

/// Mouse wheel over the island: change the system volume by `steps` notches.
#[tauri::command]
pub fn volume_step(steps: i32) {
    #[cfg(windows)]
    crate::win32::volume_keys(steps);
    #[cfg(not(windows))]
    let _ = steps;
}

/// The overlay normally never takes focus, so clicking it can't steal it from a game or editor.
/// The VLC setup form needs the keyboard: it is made focusable while the form is open.
#[tauri::command]
pub fn set_focusable(window: WebviewWindow, state: State<'_, OverlayState>, on: bool) {
    state.panel_open.store(on, Ordering::Relaxed);
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        crate::win32::set_focusable(hwnd.0 as isize, on);
    }
    if on {
        let _ = window.set_focus();
    }
}

/// The × button in the expanded view.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn set_hit_rect(state: State<'_, OverlayState>, x: f64, y: f64, w: f64, h: f64) {
    if let Ok(mut r) = state.hit.lock() {
        *r = Rect { x, y, w, h };
    }
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    app.manage(OverlayState::default());
    app.state::<OverlayState>()
        .click_through
        .store(app.state::<Settings>().get().click_through, Ordering::Relaxed);

    let window = app
        .get_webview_window("main")
        .expect("main window missing from tauri.conf.json");

    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        crate::win32::apply_overlay_styles(hwnd.0 as isize);
    }

    // Start fully click-through; the watcher thread opens it up over the pill.
    let _ = window.set_ignore_cursor_events(true);
    place(app.handle(), &window);
    let _ = window.show();

    crate::startup::migrate_autostart();
    build_tray(app)?;
    spawn_watcher(app.handle().clone(), window);
    Ok(())
}

/// Put the canvas on the top edge of the chosen monitor: centred, or with the widest pill
/// `EDGE_MARGIN` away from the left or right edge.
fn place(app: &AppHandle, window: &WebviewWindow) {
    let config = app.state::<Settings>().get();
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
    // The canvas is wider than the widest pill; let the transparent margin hang off the screen.
    let overhang = (((CANVAS_W - PILL_MAX_W) / 2.0 - EDGE_MARGIN) * scale).round() as i32;
    let x = monitor.position().x
        + match config.align {
            Align::Center => (monitor_w - width_px) / 2,
            Align::Left => -overhang,
            Align::Right => monitor_w - width_px + overhang,
        };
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
fn cursor_local(_app: &AppHandle, _window: &WebviewWindow, hwnd: Option<isize>) -> Option<(f64, f64)> {
    crate::win32::cursor_in_window(hwnd?)
}

#[cfg(not(windows))]
fn cursor_local(app: &AppHandle, window: &WebviewWindow, _hwnd: Option<isize>) -> Option<(f64, f64)> {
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
            let mut visible = true;
            let mut fullscreen = false;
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

                #[cfg(windows)]
                if last_fs.elapsed() >= FULLSCREEN_CHECK_EVERY {
                    last_fs = Instant::now();
                    fullscreen = crate::win32::fullscreen_app_running();
                }
                #[cfg(not(windows))]
                {
                    let _ = (&mut last_fs, &mut fullscreen);
                }

                let want_visible = !fullscreen && !state.user_hidden.load(Ordering::Relaxed);
                if want_visible != visible {
                    visible = want_visible;
                    let _ = if visible { window.show() } else { window.hide() };
                }

                if visible {
                    // Click-through everywhere except over the pill.
                    let hit = state.hit.lock().map(|r| *r).unwrap_or_default();
                    if hit.w <= 0.0 {
                        pause = OFF_TICK; // nothing to hover
                    }
                    if let Some((lx, ly)) = cursor_local(&app, &window, hwnd) {
                        let over_pill = hit.contains(lx, ly);
                        let want = crate::model::ignore_mouse(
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
                        if hit.near(lx, ly, NEAR_PX) {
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
fn apply(app: &AppHandle, change: impl FnOnce(&mut Config)) -> Config {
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
    let primary = window.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    (names, primary)
}

/// "Monitor: 2 of 3" for the cycle item.
fn monitor_text(app: &AppHandle, config: &Config) -> String {
    let (names, primary) = monitors(app);
    let current = config.monitor.clone().or(primary);
    let at = current.and_then(|c| names.iter().position(|n| *n == c)).unwrap_or(0);
    format!("Monitor: {} of {} (click to switch)", at + 1, names.len().max(1))
}

/// Tray items that a hotkey can change, so their check marks and texts stay right.
pub struct TrayHandles {
    click_through: CheckMenuItem<Wry>,
    downloads: CheckMenuItem<Wry>,
    reset: MenuItem<Wry>,
    monitor: MenuItem<Wry>,
    align: MenuItem<Wry>,
}

/// Do what a tray item or a hotkey asks. One place, so both behave the same.
pub fn run_action(app: &AppHandle, action: Action) {
    let tray = app.state::<TrayHandles>();
    // Move by a step; the clamp lives in `Settings::update`.
    let nudge = |delta: i64| {
        let c = apply(app, |c| c.lyrics_offset_ms += delta);
        let _ = tray.reset.set_text(offset_text(c.lyrics_offset_ms));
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
            let _ = tray.reset.set_text(offset_text(c.lyrics_offset_ms));
        }
        Action::Monitor => {
            let (names, primary) = monitors(app);
            let current = app.state::<Settings>().get().monitor.or(primary.clone());
            if let Some(next) = settings::next_monitor(&names, current.as_deref()) {
                // The primary monitor is stored as "no choice", so it stays primary if that changes.
                let stored = if Some(&next) == primary.as_ref() { None } else { Some(next) };
                let c = apply(app, |c| c.monitor = stored);
                let _ = tray.monitor.set_text(monitor_text(app, &c));
            }
        }
        Action::Position => {
            let c = apply(app, |c| c.align = c.align.next());
            let _ = tray
                .align
                .set_text(format!("Position: {} (click to switch)", c.align.label()));
        }
        Action::SaveSongs => {
            let want = !app.state::<Settings>().get().downloads;
            let root = app.state::<Settings>().get().library_root;
            if want && crate::library::downloaded_dir(root.as_deref()).is_none() {
                // Saving songs needs a library folder: ask for one instead.
                let _ = tray.downloads.set_checked(false);
                app.state::<OverlayState>().user_hidden.store(false, Ordering::Relaxed);
                let _ = app.emit("lemma://setup", "library");
            } else {
                let c = apply(app, |c| c.downloads = want);
                let _ = tray.downloads.set_checked(c.downloads);
                if !c.downloads {
                    crate::downloadrun::cancel();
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
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let handle = app.handle().clone();
    let config = app.state::<Settings>().get();

    let toggle = MenuItem::with_id(app, "toggle", "Show / hide Lemma", true, None::<&str>)?;
    let lyrics = CheckMenuItem::with_id(app, "lyrics", "Fetch lyrics", true, config.lyrics, None::<&str>)?;
    let covers = CheckMenuItem::with_id(app, "covers", "Fetch cover art", true, config.covers, None::<&str>)?;
    let viz = CheckMenuItem::with_id(app, "viz", "Live equalizer", cfg!(windows), config.visualizer, None::<&str>)?;
    let earlier = MenuItem::with_id(app, "earlier", "Show lyrics earlier (-250 ms)", true, None::<&str>)?;
    let later = MenuItem::with_id(app, "later", "Show lyrics later (+250 ms)", true, None::<&str>)?;
    let reset = MenuItem::with_id(app, "reset", offset_text(config.lyrics_offset_ms), true, None::<&str>)?;
    let timing = Submenu::with_items(app, "Lyrics timing", true, &[&earlier, &later, &reset])?;
    let monitor = MenuItem::with_id(app, "monitor", monitor_text(&handle, &config), true, None::<&str>)?;
    let align = MenuItem::with_id(
        app,
        "align",
        format!("Position: {} (click to switch)", config.align.label()),
        true,
        None::<&str>,
    )?;
    let fetch_lyrics = MenuItem::with_id(app, "batch-lyrics", Job::Lyrics.idle_text(), true, None::<&str>)?;
    let fetch_covers = MenuItem::with_id(app, "batch-covers", Job::Covers.idle_text(), true, None::<&str>)?;
    let retry = MenuItem::with_id(app, "retry", "Retry lyrics and cover for this track", true, None::<&str>)?;
    let library = Submenu::with_items(app, "Lyrics and covers", true, &[&retry, &fetch_lyrics, &fetch_covers])?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        cfg!(windows),
        crate::startup::autostart_enabled(),
        None::<&str>,
    )?;
    let update = MenuItem::with_id(app, "update", crate::updaterun::CHECK_TEXT, true, None::<&str>)?;
    crate::updaterun::start(&handle, update.clone());
    let vlc_setup = MenuItem::with_id(app, "vlc-setup", "VLC setup...", true, None::<&str>)?;
    let downloads = CheckMenuItem::with_id(
        app,
        "downloads",
        "Save playing Spotify / YouTube Music songs",
        true,
        config.downloads,
        None::<&str>,
    )?;
    let subtitles = CheckMenuItem::with_id(
        app,
        "subtitles",
        "Subtitles for YouTube and other videos",
        true,
        config.subtitles,
        None::<&str>,
    )?;
    let clock = CheckMenuItem::with_id(app, "clock", "Clock in the small island", true, config.clock, None::<&str>)?;
    let click_through = CheckMenuItem::with_id(
        app,
        "click-through",
        "Click-through (fades when hovered)",
        true,
        config.click_through,
        None::<&str>,
    )?;
    let library_folder = MenuItem::with_id(app, "library-folder", "Library folder...", true, None::<&str>)?;
    let logs = MenuItem::with_id(app, "logs", "Open logs folder", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle,
            &PredefinedMenuItem::separator(app)?,
            &lyrics,
            &covers,
            &viz,
            &timing,
            &library,
            &PredefinedMenuItem::separator(app)?,
            &clock,
            &click_through,
            &monitor,
            &align,
            &PredefinedMenuItem::separator(app)?,
            &downloads,
            &subtitles,
            &library_folder,
            &vlc_setup,
            &autostart,
            &update,
            &logs,
            &quit,
        ],
    )?;

    app.manage(TrayHandles {
        click_through: click_through.clone(),
        downloads: downloads.clone(),
        reset: reset.clone(),
        monitor: monitor.clone(),
        align: align.clone(),
    });

    let mut tray = TrayIconBuilder::with_id(crate::batchrun::TRAY_ID)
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
                "subtitles" => {
                    let want = !app.state::<Settings>().get().subtitles;
                    let c = apply(app, |c| c.subtitles = want);
                    let _ = subtitles.set_checked(c.subtitles);
                }
                "clock" => {
                    let want = !app.state::<Settings>().get().clock;
                    let c = apply(app, |c| c.clock = want);
                    let _ = clock.set_checked(c.clock);
                }
                "click-through" => run_action(app, Action::ClickThrough),
                "earlier" => run_action(app, Action::Earlier),
                "later" => run_action(app, Action::Later),
                "reset" => run_action(app, Action::ResetTiming),
                "monitor" => run_action(app, Action::Monitor),
                "align" => run_action(app, Action::Position),
                "retry" => run_action(app, Action::Retry),
                "batch-lyrics" => {
                    crate::batchrun::toggle(app, Job::Lyrics, fetch_lyrics.clone(), fetch_covers.clone());
                }
                "batch-covers" => {
                    crate::batchrun::toggle(app, Job::Covers, fetch_covers.clone(), fetch_lyrics.clone());
                }
                "vlc-setup" | "library-folder" => {
                    // Make sure the island is on screen, then ask the UI to open the form.
                    app.state::<OverlayState>().user_hidden.store(false, Ordering::Relaxed);
                    let kind = if event.id.as_ref() == "vlc-setup" { "vlc" } else { "library" };
                    let _ = app.emit("lemma://setup", kind);
                }
                "update" => crate::updaterun::click(app, update.clone()),
                "autostart" => {
                    let want = !crate::startup::autostart_enabled();
                    crate::startup::set_autostart(want);
                    // Show what is really in the registry, even if the change failed.
                    let _ = autostart.set_checked(crate::startup::autostart_enabled());
                }
                "logs" => {
                    if let Some(dir) = crate::paths::app_dir() {
                        crate::startup::open_folder(&dir);
                    }
                }
                "quit" => app.exit(0),
                _ => {}
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
