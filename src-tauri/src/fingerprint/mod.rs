//! Name a local file by its sound (Update 26): decode it, make a Chromaprint fingerprint, ask
//! AcoustID, remember the answer. `decode`, `acoustid` and `names` are pure (tested here);
//! `fingerprintrun.rs` holds the Tauri glue.

pub mod acoustid;
pub mod decode;
pub mod fingerprintrun;
pub mod names;

use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};

/// Samples used for the fingerprint: AcoustID needs about 30 s, and the ones near the start of a
/// song are the most alike between rips, so 120 s is plenty and keeps decoding quick.
pub const SECONDS: u32 = 120;

/// The compressed fingerprint, URL-safe base64 (what AcoustID's `fingerprint` field wants).
pub fn fingerprint(samples: &[i16], sample_rate: u32, channels: u32) -> Result<String, String> {
    use base64::Engine;
    let config = Configuration::preset_test2();
    let mut printer = Fingerprinter::new(&config);
    printer
        .start(sample_rate, channels)
        .map_err(|e| format!("can't start the fingerprint: {e:?}"))?;
    printer.consume(samples);
    printer.finish();
    let raw = printer.fingerprint();
    if raw.is_empty() {
        return Err("the audio was too short to fingerprint".into());
    }
    let bytes = FingerprintCompressor::from(&config).compress(raw);
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}
