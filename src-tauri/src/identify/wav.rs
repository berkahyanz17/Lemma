//! Small helpers for the captured audio. Pure.

/// Below this peak the "recording" is silence: nothing is playing, so there is nothing to fingerprint.
const SILENCE_PEAK: f32 = 0.003;

/// Nothing audible in the recording.
pub fn is_silent(samples: &[f32]) -> bool {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs())) < SILENCE_PEAK
}

/// Loudness 0..1 of a block, for the rings on the island (RMS, lifted so quiet music still moves them).
pub fn level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
    (rms * 4.0).sqrt().clamp(0.0, 1.0)
}

/// 16-bit samples for the fingerprinter (it resamples and mixes down itself).
pub fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
        .collect()
}

/// A 16-bit mono WAV file in memory.
pub fn mono_wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_detected_and_quiet_music_is_not() {
        assert!(is_silent(&vec![0.0; 1000]));
        assert!(is_silent(&vec![0.001; 1000]));
        assert!(!is_silent(&[0.0, 0.05, 0.0]));
        assert!(is_silent(&[]));
    }

    #[test]
    fn level_is_between_zero_and_one_and_grows_with_volume() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0.0; 64]), 0.0);
        let quiet = level(&[0.01; 64]);
        let loud = level(&[0.5; 64]);
        assert!(quiet > 0.0 && quiet < loud && loud <= 1.0);
        assert_eq!(level(&[1.0; 64]), 1.0);
    }

    #[test]
    fn float_samples_become_16_bit_and_are_clamped() {
        assert_eq!(
            to_i16(&[0.0, 1.0, -1.0, 2.0, -2.0, 0.5]),
            vec![0, 32767, -32767, 32767, -32767, 16384]
        );
        assert!(to_i16(&[]).is_empty());
    }

    #[test]
    fn a_wav_has_a_44_byte_header_and_the_samples() {
        let w = mono_wav(&[1, -2, 3], 16_000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 16_000);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), -2);
    }
}
