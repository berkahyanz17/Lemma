//! Audio analysis for the equalizer: mono samples in, a few smoothed band levels out.
//! Pure (std only) so it can be unit-tested; `wasapi.rs` feeds it from the system audio.

pub mod vizrun;
#[cfg(windows)]
pub mod wasapi;

use std::f32::consts::PI;

/// Bars in the equalizer.
pub const BANDS: usize = 4;
pub const FFT_SIZE: usize = 1024;

/// Frequency ranges of the bars, Hz: bass, low-mid, high-mid, treble.
const EDGES_HZ: [f32; BANDS + 1] = [40.0, 250.0, 1_000.0, 4_000.0, 12_000.0];
/// Levels below this (dBFS) read as silence, 0 dBFS as a full bar.
const FLOOR_DB: f32 = -62.0;
/// Per analysis step: how quickly a bar rises and how slowly it falls (fractions of the gap).
const ATTACK: f32 = 0.65;
const DECAY: f32 = 0.18;

pub struct Analyzer {
    ring: Vec<f32>,
    write: usize,
    window: Vec<f32>,
    /// FFT bin range of each band.
    bins: [(usize, usize); BANDS],
    smoothed: [f32; BANDS],
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        let hz_per_bin = sr / FFT_SIZE as f32;
        let nyquist_bin = FFT_SIZE / 2 - 1;
        let mut bins = [(0, 0); BANDS];
        for (i, b) in bins.iter_mut().enumerate() {
            let lo = ((EDGES_HZ[i] / hz_per_bin).round() as usize).clamp(1, nyquist_bin);
            let hi = ((EDGES_HZ[i + 1] / hz_per_bin).round() as usize).clamp(lo, nyquist_bin);
            *b = (lo, hi);
        }
        Self {
            ring: vec![0.0; FFT_SIZE],
            write: 0,
            window,
            bins,
            smoothed: [0.0; BANDS],
        }
    }

    /// Add mono samples (any amount; the newest `FFT_SIZE` are kept).
    pub fn push(&mut self, samples: &[f32]) {
        for &s in samples {
            self.ring[self.write] = s;
            self.write = (self.write + 1) % FFT_SIZE;
        }
    }

    /// Add `n` samples of silence (no audio arrived), so the bars fall instead of freezing.
    pub fn push_silence(&mut self, n: usize) {
        for _ in 0..n.min(FFT_SIZE) {
            self.ring[self.write] = 0.0;
            self.write = (self.write + 1) % FFT_SIZE;
        }
    }

    /// Analyse the latest samples: band levels 0..1, smoothed over time.
    pub fn bands(&mut self) -> [f32; BANDS] {
        let mut re = vec![0.0f32; FFT_SIZE];
        let mut im = vec![0.0f32; FFT_SIZE];
        for i in 0..FFT_SIZE {
            re[i] = self.ring[(self.write + i) % FFT_SIZE] * self.window[i];
        }
        fft(&mut re, &mut im);

        // A full-scale sine through a Hann window peaks at FFT_SIZE / 4 in its bin.
        let norm = FFT_SIZE as f32 / 4.0;
        for (band, &(lo, hi)) in self.bins.iter().enumerate() {
            let mut peak = 0.0f32;
            for k in lo..=hi {
                peak = peak.max((re[k] * re[k] + im[k] * im[k]).sqrt() / norm);
            }
            let db = 20.0 * peak.max(1e-6).log10();
            let level = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
            let s = &mut self.smoothed[band];
            let rate = if level > *s { ATTACK } else { DECAY };
            *s += (level - *s) * rate;
        }
        self.smoothed
    }
}

/// In-place radix-2 FFT; `re.len()` must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// Average interleaved frames down to mono.
pub fn downmix(interleaved: &[f32], channels: usize) -> Vec<f32> {
    let ch = channels.max(1);
    interleaved
        .chunks_exact(ch)
        .map(|frame| frame.iter().sum::<f32>() / ch as f32)
        .collect()
}

/// 16-bit PCM to floats in -1..1.
pub fn i16_to_f32(samples: &[i16]) -> Vec<f32> {
    samples.iter().map(|&s| s as f32 / 32_768.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, sr: u32, n: usize, amp: f32) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * PI * hz * i as f32 / sr as f32).sin())
            .collect()
    }

    /// Feed audio in chunks like the capture loop does and return the last bands.
    fn run(a: &mut Analyzer, samples: &[f32]) -> [f32; BANDS] {
        let mut out = [0.0; BANDS];
        for chunk in samples.chunks(480) {
            a.push(chunk);
            out = a.bands();
        }
        out
    }

    fn loudest(b: &[f32; BANDS]) -> usize {
        (0..BANDS).max_by(|&x, &y| b[x].total_cmp(&b[y])).unwrap()
    }

    #[test]
    fn fft_finds_a_pure_tone_in_the_right_bin() {
        let n = 64;
        let mut re: Vec<f32> = (0..n)
            .map(|i| (2.0 * PI * 5.0 * i as f32 / n as f32).cos())
            .collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..n)
            .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt())
            .collect();
        assert!((mag[5] - n as f32 / 2.0).abs() < 1e-2);
        assert!(mag[3] < 1e-2 && mag[8] < 1e-2);
    }

    #[test]
    fn tones_light_the_matching_bar() {
        for (hz, band) in [(100.0, 0), (500.0, 1), (2_000.0, 2), (8_000.0, 3)] {
            let mut a = Analyzer::new(48_000);
            let b = run(&mut a, &sine(hz, 48_000, 48_000 / 4, 0.8));
            assert_eq!(loudest(&b), band, "{hz} Hz gave {b:?}");
            assert!(b[band] > 0.6, "{hz} Hz should be a strong bar: {b:?}");
        }
    }

    #[test]
    fn works_at_44100_too() {
        let mut a = Analyzer::new(44_100);
        let b = run(&mut a, &sine(500.0, 44_100, 11_025, 0.8));
        assert_eq!(loudest(&b), 1);
    }

    #[test]
    fn silence_is_zero_and_loud_is_full() {
        let mut a = Analyzer::new(48_000);
        assert_eq!(run(&mut a, &vec![0.0; 4_800]), [0.0; BANDS]);
        let b = run(&mut a, &sine(1_000.0, 48_000, 12_000, 1.0));
        assert!(b.iter().cloned().fold(0.0, f32::max) > 0.9, "{b:?}");
    }

    #[test]
    fn quiet_audio_reads_lower_than_loud() {
        let mut quiet = Analyzer::new(48_000);
        let mut loud = Analyzer::new(48_000);
        let q = run(&mut quiet, &sine(500.0, 48_000, 12_000, 0.01));
        let l = run(&mut loud, &sine(500.0, 48_000, 12_000, 0.8));
        assert!(q[1] < l[1] - 0.3, "quiet {q:?} loud {l:?}");
    }

    #[test]
    fn bars_fall_when_the_audio_stops() {
        let mut a = Analyzer::new(48_000);
        let loud = run(&mut a, &sine(500.0, 48_000, 12_000, 0.8));
        assert!(loud[1] > 0.6);
        // no packets: push silence like the capture loop does
        let mut last = loud;
        for _ in 0..40 {
            a.push_silence(1_600);
            last = a.bands();
        }
        assert!(last[1] < 0.05, "{last:?}");
    }

    #[test]
    fn bar_values_stay_in_range() {
        let mut a = Analyzer::new(48_000);
        let noise: Vec<f32> = (0..20_000)
            .map(|i| ((i * 7919) % 2001) as f32 / 1000.0 - 1.0)
            .collect();
        for v in run(&mut a, &noise) {
            assert!((0.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn downmix_and_convert() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(downmix(&[1.0, 2.0, 3.0], 1), vec![1.0, 2.0, 3.0]);
        assert_eq!(
            downmix(&[1.0, 2.0, 3.0], 2),
            vec![1.5],
            "a trailing partial frame is dropped"
        );
        assert_eq!(i16_to_f32(&[0, 16_384, -32_768]), vec![0.0, 0.5, -1.0]);
    }
}
