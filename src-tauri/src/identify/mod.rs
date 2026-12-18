//! Identify a song from what the PC is playing. `wav` and `audd` are pure (tested with a mock
//! server); `identifyrun.rs` holds the Tauri glue and the Windows capture.

pub mod audd;
pub mod identifyrun;
pub mod pace;
pub mod wav;
