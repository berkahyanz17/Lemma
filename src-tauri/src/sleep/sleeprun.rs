//! The sleep timer thread and its glue: one state in memory, a tick every half second, the fade, the pause,
//! and the volume put back afterwards (also on cancel, quit, and at the next start after a crash).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use super::plan::{self, Saved, Target};
use crate::media::model::Cmd;
use crate::media::MediaHandle;
use crate::shell::overlay::flash;

struct Timer {
    end: Instant,
    minutes: u32,
}

static TIMER: Mutex<Option<Timer>> = Mutex::new(None);
/// The volume from before the fade (`Some` while a fade is under way).
static FADE: Mutex<Option<Saved>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> {
    crate::shell::paths::app_dir().map(|d| d.join("sleep-volume.txt"))
}

fn system_get() -> Option<f32> {
    #[cfg(windows)]
    {
        super::volume::get()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn set_volume(app: &AppHandle, target: Target, level: f32) {
    match target {
        // VLC's raw volume is 0..512 with 256 = 100%.
        Target::Vlc => app
            .state::<MediaHandle>()
            .send(Cmd::SetVolume((level * 256.0).round() as i32)),
        Target::System => {
            #[cfg(windows)]
            super::volume::set(level);
        }
    }
}

fn emit_left(app: &AppHandle, left: Option<u64>) {
    let _ = app.emit("sleep://left", left);
}

/// Put the volume back after a fade and delete the file. Safe to call at any time.
pub fn restore_now(app: &AppHandle) {
    let saved = FADE.lock().ok().and_then(|mut f| f.take());
    if let Some(s) = saved {
        set_volume(app, s.target, s.level);
        if let Some(p) = file() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// At start: a file left by a crash mid-fade means the volume is still low; put it back.
pub fn recover(app: &AppHandle) {
    let Some(path) = file() else { return };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Some(s) = plan::parse(&text) {
        set_volume(app, s.target, s.level);
    }
    let _ = std::fs::remove_file(path);
}

/// The hotkey / button: off, 15, 30, 45, 60, 90, off...
pub fn cycle(app: &AppHandle) {
    restore_now(app);
    let next = {
        let mut t = TIMER.lock().unwrap_or_else(|e| e.into_inner());
        let next = plan::next_preset(t.as_ref().map(|t| t.minutes));
        *t = next.map(|m| Timer {
            end: Instant::now() + Duration::from_secs(u64::from(m) * 60),
            minutes: m,
        });
        next
    };
    match next {
        Some(m) => {
            flash(
                app,
                &format!("Sleep timer: {m} min"),
                "Pauses the music, fading out first",
            );
            emit_left(app, Some(u64::from(m) * 60));
        }
        None => {
            flash(app, "Sleep timer off", "");
            emit_left(app, None);
        }
    }
}

fn left_s() -> Option<f64> {
    let t = TIMER.lock().ok()?;
    t.as_ref().map(|t| {
        t.end
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
    })
}

/// Remember the volume before the fade starts, in memory and in the file.
fn begin_fade(app: &AppHandle) {
    let (player, vlc_percent) = app.state::<MediaHandle>().app_and_volume();
    let saved = if player == "VLC" {
        Some(Saved {
            target: Target::Vlc,
            level: f32::from(vlc_percent) / 100.0,
        })
    } else {
        system_get().map(|level| Saved {
            target: Target::System,
            level,
        })
    };
    // A fade that cannot read the volume is skipped; the music is still paused at the end.
    let mut slot = FADE.lock().unwrap_or_else(|e| e.into_inner());
    *slot = saved;
    if let (Some(s), Some(p)) = (saved, file()) {
        let _ = std::fs::write(p, plan::render(&s));
    }
}

fn finish(app: &AppHandle) {
    let handle = app.state::<MediaHandle>();
    if handle.playing() {
        handle.send(Cmd::PlayPause);
    }
    // Let the pause take effect before the volume comes back, or the last second would be loud.
    std::thread::sleep(Duration::from_millis(1500));
    restore_now(app);
    if let Ok(mut t) = TIMER.lock() {
        *t = None;
    }
    emit_left(app, None);
    flash(app, "Sleep timer: paused", "Sleep well");
}

pub fn start(app: &AppHandle) {
    recover(app);
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("sleep".into())
        .spawn(move || {
            let mut last_emit = u64::MAX;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let Some(left) = left_s() else {
                        last_emit = u64::MAX;
                        return;
                    };
                    if left <= plan::FADE_S {
                        if FADE.lock().map(|f| f.is_none()).unwrap_or(true) && left > 0.0 {
                            begin_fade(&app);
                        }
                        let saved = FADE.lock().ok().and_then(|f| *f);
                        if let Some(s) = saved {
                            set_volume(&app, s.target, plan::fade_level(s.level, left));
                        }
                    }
                    if left <= 0.0 {
                        finish(&app);
                        return;
                    }
                    let whole = left.ceil() as u64;
                    if whole != last_emit {
                        last_emit = whole;
                        emit_left(&app, Some(whole));
                    }
                }));
                if result.is_err() {
                    crate::shell::crash::append("sleep thread panicked");
                }
            }
        });
}
