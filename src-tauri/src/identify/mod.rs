//! Identify a song from what the PC is playing (Update 27): record a short clip, fingerprint it on
//! this PC and ask AcoustID (free, only the fingerprint leaves). `wav` and `pace` are pure; the
//! fingerprint and the AcoustID call live in `fingerprint/`; `identifyrun.rs` holds the Tauri glue
//! and the Windows capture.

pub mod identifyrun;
pub mod pace;
pub mod wav;
