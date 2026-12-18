//! Turn captured audio into a small WAV file for the recognition service. Pure.

/// Sample rate sent to the service: plenty for fingerprinting, small to upload (10 s is about 440 kB).
pub const SEND_RATE: u32 = 22_050;

/// Below this peak the "recording" is silence: nothing is playing, so nothing is worth sending.
const SILENCE_PEAK: f32 = 0.003;

/// Mix interleaved frames down to mono.
pub fn downmix(interleaved: &[f32], channels: usize) -> Vec<f32> {
    let ch = channels.max(1);
    interleaved
        .chunks_exact(ch)
        .map(|f| f.iter().sum::<f32>() / ch as f32)
        .collect()
}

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

/// Linear-interpolation resampling. Good enough for fingerprinting; no filter, music has little above 10 kHz that matters.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = (input.len() as f64 / ratio).floor() as usize;
    (0..n)
        .map(|i| {
            let pos = i as f64 * ratio;
            let a = pos.floor() as usize;
            let frac = (pos - a as f64) as f32;
            let x = input[a.min(input.len() - 1)];
            let y = input[(a + 1).min(input.len() - 1)];
            x + (y - x) * frac
        })
        .collect()
}

/// A 16-bit mono PCM WAV file.
pub fn wav_bytes(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Captured stereo-or-more audio at `rate` as the WAV to upload.
pub fn prepare(interleaved: &[f32], channels: usize, rate: u32) -> Vec<u8> {
    let mono = downmix(interleaved, channels);
    wav_bytes(&resample(&mono, rate, SEND_RATE), SEND_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(downmix(&[0.2, 0.4], 1), vec![0.2, 0.4]);
        assert_eq!(downmix(&[1.0, 1.0, 1.0], 2), vec![1.0], "a trailing half frame is dropped");
    }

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
    fn resampling_changes_the_length_by_the_ratio() {
        let one_second: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let out = resample(&one_second, 48_000, 22_050);
        assert!((out.len() as i64 - 22_050).abs() <= 1, "{}", out.len());
        assert_eq!(resample(&one_second, 48_000, 48_000).len(), 48_000);
        assert!(resample(&[], 48_000, 22_050).is_empty());
    }

    #[test]
    fn a_ramp_stays_a_ramp_after_resampling() {
        let ramp: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
        let out = resample(&ramp, 1000, 500);
        assert!(out.windows(2).all(|w| w[1] > w[0]));
        assert!((out[10] - 0.02).abs() < 0.001);
    }

    #[test]
    fn the_wav_header_and_size_are_right() {
        let w = wav_bytes(&[0.0, 1.0, -1.0], 22_050);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 22_050);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 6);
        assert_eq!(i16::from_le_bytes(w[46..48].try_into().unwrap()), 32767);
        assert_eq!(i16::from_le_bytes(w[48..50].try_into().unwrap()), -32767);
        assert_eq!(w.len(), 44 + 6);
    }

    #[test]
    fn ten_seconds_of_stereo_48k_is_a_small_upload() {
        let audio = vec![0.1f32; 48_000 * 2 * 10];
        let w = prepare(&audio, 2, 48_000);
        assert!(w.len() < 460_000 && w.len() > 400_000, "{}", w.len());
    }
}
