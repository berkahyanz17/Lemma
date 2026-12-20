//! Sleep timer (Update 34): pause the player after 15..90 minutes, with a 30 s volume fade-out.
//! `plan.rs` is pure (presets, fade curve, the file that undoes a fade after a crash);
//! `sleeprun.rs` is the thread and the glue; `volume.rs` is the Windows master volume.

pub mod plan;
pub mod sleeprun;
#[cfg(windows)]
pub mod volume;
