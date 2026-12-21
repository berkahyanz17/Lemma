//! Identify a song from what the PC is playing: record a short clip, then try, in order, (1) the
//! local library (`landmark` + `lmkstore`, learned in the background by `indexrun` through
//! `indexer`; Update 37), (2) AcoustID (`fingerprint/`), (3) an optional Gemini guess (`gemini`,
//! needs the user's own key). `wav`, `pace`, `landmark`, `lmkstore`, `indexer` and `gemini` are
//! testable without Tauri; `identifyrun.rs` holds the Tauri glue and the Windows capture.

pub mod gemini;
pub mod identifyrun;
pub mod indexrun;
pub mod indexer;
pub mod landmark;
pub mod lmkstore;
pub mod pace;
pub mod wav;
