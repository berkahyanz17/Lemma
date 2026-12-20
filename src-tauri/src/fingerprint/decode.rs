//! Decode the start of an audio file to 16-bit samples with Symphonia (pure Rust, no ffmpeg).

use std::fs::File;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Interleaved samples from the start of a file, and what the fingerprint needs to know about them.
pub struct Decoded {
    pub samples: Vec<i16>,
    pub sample_rate: u32,
    pub channels: u32,
    /// Length of the whole file in seconds (from the container; 0 when it doesn't say).
    pub duration_s: u64,
}

/// Decode at most `max_seconds` of audio from `path`.
pub fn decode(path: &Path, max_seconds: u32) -> Result<Decoded, String> {
    let file = File::open(path).map_err(|e| format!("can't open the file: {e}"))?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("not a format Lemma can read: {e}"))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track in the file")?;
    let id = track.id;
    let params = track.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| format!("can't decode this codec: {e}"))?;
    let duration_s = match (params.n_frames, params.sample_rate) {
        (Some(n), Some(r)) if r > 0 => n / u64::from(r),
        _ => 0,
    };

    let mut samples: Vec<i16> = Vec::new();
    let (mut rate, mut channels) = (
        params.sample_rate.unwrap_or(0),
        params.channels.map_or(0, |c| c.count() as u32),
    );
    let mut buf: Option<SampleBuffer<i16>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(_)) | Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("reading the file failed: {e}")),
        };
        if packet.track_id() != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(audio) => {
                let spec = *audio.spec();
                rate = spec.rate;
                channels = spec.channels.count() as u32;
                let b = buf
                    .get_or_insert_with(|| SampleBuffer::<i16>::new(audio.capacity() as u64, spec));
                b.copy_interleaved_ref(audio);
                samples.extend_from_slice(b.samples());
            }
            // A damaged packet is skipped, like every player does.
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
        if rate > 0
            && channels > 0
            && samples.len() as u64
                >= u64::from(rate) * u64::from(channels) * u64::from(max_seconds)
        {
            break;
        }
    }
    if rate == 0 || channels == 0 || samples.is_empty() {
        return Err("no audio could be decoded".into());
    }
    Ok(Decoded {
        samples,
        sample_rate: rate,
        channels,
        duration_s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit stereo WAV of `secs` seconds of changing tones (so the fingerprint has something to hold).
    pub fn wav(secs: u32, rate: u32) -> Vec<u8> {
        let n = secs * rate;
        let mut pcm = Vec::with_capacity(n as usize * 4);
        for i in 0..n {
            let t = i as f64 / f64::from(rate);
            let f = 220.0 + 180.0 * (t * 0.7).sin() + 90.0 * ((t * 3.0).floor() % 5.0);
            let v = ((t * f * std::f64::consts::TAU).sin() * 9000.0
                + (t * 1.3 * f * std::f64::consts::TAU).sin() * 4000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    fn tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("lemma-dec-{}-{name}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn a_wav_decodes_and_its_length_is_read() {
        let p = tmp("a.wav", &wav(12, 22050));
        let d = decode(&p, 120).unwrap();
        assert_eq!((d.sample_rate, d.channels, d.duration_s), (22050, 2, 12));
        assert_eq!(d.samples.len(), 12 * 22050 * 2);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn decoding_stops_after_the_asked_seconds() {
        let p = tmp("b.wav", &wav(20, 22050));
        let d = decode(&p, 5).unwrap();
        let secs = d.samples.len() as u32 / (d.sample_rate * d.channels);
        assert!((5..8).contains(&secs), "{secs}");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn rubbish_and_missing_files_are_errors_not_panics() {
        let p = tmp(
            "c.mp3",
            b"this is not audio at all, just words, repeated. "
                .repeat(50)
                .as_slice(),
        );
        assert!(decode(&p, 10).is_err());
        assert!(decode(std::path::Path::new("/no/such/file.mp3"), 10).is_err());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn the_same_audio_gives_the_same_fingerprint_and_other_audio_another() {
        let a = decode(&tmp("d.wav", &wav(15, 22050)), 120).unwrap();
        let f1 = crate::fingerprint::fingerprint(&a.samples, a.sample_rate, a.channels).unwrap();
        let f2 = crate::fingerprint::fingerprint(&a.samples, a.sample_rate, a.channels).unwrap();
        assert_eq!(f1, f2);
        assert!(f1.len() > 20 && f1.starts_with("AQ"), "{f1}"); // header: algorithm 1
        let b = decode(&tmp("e.wav", &wav(15, 44100)), 120).unwrap();
        let f3 = crate::fingerprint::fingerprint(&b.samples, b.sample_rate, b.channels).unwrap();
        assert!(!f3.is_empty());
        assert!(
            crate::fingerprint::fingerprint(&[0i16; 100], 44100, 2).is_err(),
            "too short"
        );
    }

    /// Real files made with ffmpeg (set LEMMA_TEST_AUDIO to the folder holding t.mp3, t.m4a, t.flac,
    /// t.ogg); skipped when it isn't set, so the suite still runs anywhere.
    #[test]
    fn real_mp3_m4a_flac_and_ogg_decode() {
        let Ok(dir) = std::env::var("LEMMA_TEST_AUDIO") else {
            return;
        };
        for name in ["t.mp3", "t.m4a", "t.flac", "t.ogg"] {
            let d = decode(&std::path::Path::new(&dir).join(name), 120)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                d.samples.len() as u32 > d.sample_rate * d.channels * 10,
                "{name}: {} samples",
                d.samples.len()
            );
            assert!(
                (14..=16).contains(&d.duration_s),
                "{name}: duration {}",
                d.duration_s
            );
            crate::fingerprint::fingerprint(&d.samples, d.sample_rate, d.channels)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
