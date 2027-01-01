//! Landmark fingerprints (Update 37), std only. A song becomes a list of `(hash, frame)` pairs:
//! the loudest spectrum peaks are paired with peaks that follow them closely, and each pair
//! (two frequencies and the gap between them) is one 24-bit hash. A clip from anywhere in a song
//! shares many hashes with it at one constant time offset; that offset is what `ClipIndex` votes for.
//! Everything works on mono audio at 8 kHz, so any file or capture format goes through `to_mono_8k`.

use std::collections::HashMap;

pub const RATE: u32 = 8000;
const FFT: usize = 1024;
const HOP: usize = 512;
/// Spectrum range used for peaks (bins of 7.8 Hz): about 94 Hz to 3.7 kHz.
const LO_BIN: usize = 12;
const HI_BIN: usize = 480;
/// Band edges, one strongest peak per band and frame.
const BANDS: [usize; 6] = [12, 24, 48, 96, 192, 480];
const PEAKS_PER_FRAME: usize = 2;
const FAN: usize = 2;
/// A pair's second peak comes 1..=MAX_DT frames after the first.
const MAX_DT: u32 = 48;
/// Frames quieter than this (mean magnitude) hold no peaks.
const QUIET: f32 = 0.05;
/// Votes needed for a match, and how far ahead of the runner-up it must be.
pub const MIN_VOTES: u32 = 8;

/// Frames per second of the `frame` numbers in hashes.
pub fn frames_per_second() -> f32 {
    RATE as f32 / HOP as f32
}

/// Interleaved samples to mono at 8 kHz. Each output sample is the average of the input it
/// covers, which also works as the low-pass filter before dropping samples.
pub fn to_mono_8k(interleaved: &[f32], channels: usize, rate: u32) -> Vec<f32> {
    to_mono(interleaved, channels, rate, RATE)
}

/// The same for any target rate.
pub fn to_mono(interleaved: &[f32], channels: usize, rate: u32, target: u32) -> Vec<f32> {
    let ch = channels.max(1);
    if rate == 0 || interleaved.len() < ch {
        return Vec::new();
    }
    let frames = interleaved.len() / ch;
    let mono = |i: usize| -> f32 {
        let s = &interleaved[i * ch..i * ch + ch];
        s.iter().sum::<f32>() / ch as f32
    };
    let step = f64::from(rate) / f64::from(target.max(1));
    let n = (frames as f64 / step) as usize;
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let a = (k as f64 * step) as usize;
        let b = (((k + 1) as f64 * step) as usize).clamp(a + 1, frames);
        let mut sum = 0.0;
        for i in a..b {
            sum += mono(i);
        }
        out.push(sum / (b - a) as f32);
    }
    out
}

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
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
        let ang = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// `(frame, bin)` of the chosen peaks, in time order.
fn peaks(mono: &[f32]) -> Vec<(u32, u32)> {
    if mono.len() < FFT {
        return Vec::new();
    }
    let window: Vec<f32> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
        .collect();
    let mut out = Vec::new();
    let (mut re, mut im) = (vec![0.0f32; FFT], vec![0.0f32; FFT]);
    let mut frame = 0u32;
    let mut at = 0;
    while at + FFT <= mono.len() {
        for i in 0..FFT {
            re[i] = mono[at + i] * window[i];
            im[i] = 0.0;
        }
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (LO_BIN..HI_BIN)
            .map(|b| (re[b] * re[b] + im[b] * im[b]).sqrt())
            .collect();
        let mean = mag.iter().sum::<f32>() / mag.len() as f32;
        if mean > QUIET {
            let mut cand: Vec<(f32, u32)> = Vec::new();
            for w in BANDS.windows(2) {
                let (lo, hi) = (w[0], w[1]);
                let best = (lo..hi)
                    .max_by(|&a, &b| mag[a - LO_BIN].total_cmp(&mag[b - LO_BIN]))
                    .unwrap_or(lo);
                let m = mag[best - LO_BIN];
                if m > mean * 1.5 {
                    cand.push((m, best as u32));
                }
            }
            cand.sort_by(|a, b| b.0.total_cmp(&a.0));
            cand.truncate(PEAKS_PER_FRAME);
            cand.sort_by_key(|c| c.1);
            out.extend(cand.into_iter().map(|(_, bin)| (frame, bin)));
        }
        frame += 1;
        at += HOP;
    }
    out
}

fn hash(f1: u32, f2: u32, dt: u32) -> u32 {
    (f1 & 0x1ff) << 15 | (f2 & 0x1ff) << 6 | (dt & 0x3f)
}

/// The landmark hashes of mono 8 kHz audio: `(hash, frame of the first peak)`.
pub fn hashes(mono: &[f32]) -> Vec<(u32, u32)> {
    let p = peaks(mono);
    let mut out = Vec::new();
    for (i, &(t1, f1)) in p.iter().enumerate() {
        let mut taken = 0;
        for &(t2, f2) in &p[i + 1..] {
            let dt = t2 - t1;
            if dt > MAX_DT {
                break;
            }
            if dt == 0 {
                continue;
            }
            out.push((hash(f1, f2, dt), t1));
            taken += 1;
            if taken == FAN {
                break;
            }
        }
    }
    out
}

/// What a clip is compared against: its hashes, each also with a gap one frame shorter and
/// longer (a clip does not start on the library's frame grid).
pub struct ClipIndex {
    by_hash: HashMap<u32, Vec<u32>>,
    votes: HashMap<(u32, i64), u32>,
}

/// The best track found by `ClipIndex::best`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Best {
    pub track: u32,
    pub votes: u32,
    /// Frame of the track where the clip starts.
    pub offset: i64,
}

impl ClipIndex {
    pub fn new(clip: &[(u32, u32)]) -> Self {
        let mut by_hash: HashMap<u32, Vec<u32>> = HashMap::new();
        for &(h, t) in clip {
            let dt = h & 0x3f;
            let base = h & !0x3f;
            for d in [dt, dt.wrapping_sub(1) & 0x3f, (dt + 1) & 0x3f] {
                if d == 0 {
                    continue;
                }
                by_hash.entry(base | d).or_default().push(t);
            }
        }
        Self {
            by_hash,
            votes: HashMap::new(),
        }
    }

    /// Count the hashes of one track (any number of calls per track id).
    pub fn vote(&mut self, track: u32, entries: impl Iterator<Item = (u32, u32)>) {
        for (h, t) in entries {
            if let Some(times) = self.by_hash.get(&h) {
                for &tc in times {
                    *self
                        .votes
                        .entry((track, i64::from(t) - i64::from(tc)))
                        .or_insert(0) += 1;
                }
            }
        }
    }

    /// The track with the most votes at one offset (neighbouring offsets count too), if it has
    /// enough and clearly beats every other track.
    #[cfg(test)]
    pub fn best(&self) -> Option<Best> {
        self.best_by(|_, _| false)
    }

    /// Like `best`, but tracks that `same(leader, other)` calls the same song (a second stored
    /// copy) do not count as competitors.
    pub fn best_by(&self, same: impl Fn(u32, u32) -> bool) -> Option<Best> {
        let (first, second) = self.top_by(same)?;
        (first.votes >= MIN_VOTES && first.votes * 2 >= second * 3).then_some(first)
    }

    /// The leading track and the runner-up's votes, whatever they are (for the log when nothing
    /// is accepted). The runner-up is taken from the tracks that are not the leader's song.
    pub fn top_by(&self, same: impl Fn(u32, u32) -> bool) -> Option<(Best, u32)> {
        let ranked = self.ranked();
        let first = *ranked.first()?;
        let second = ranked
            .iter()
            .skip(1)
            .find(|r| !same(first.track, r.track))
            .map_or(0, |r| r.votes);
        Some((first, second))
    }

    /// Every track with at least one vote, most votes first (equal votes: lower track id first).
    pub fn ranked(&self) -> Vec<Best> {
        let score = |track: u32, off: i64| -> u32 {
            (off - 1..=off + 1)
                .map(|o| self.votes.get(&(track, o)).copied().unwrap_or(0))
                .sum()
        };
        let mut per_track: HashMap<u32, (u32, i64)> = HashMap::new();
        for &(track, off) in self.votes.keys() {
            let s = score(track, off);
            let e = per_track.entry(track).or_insert((0, off));
            if s > e.0 {
                *e = (s, off);
            }
        }
        let mut ranked: Vec<Best> = per_track
            .into_iter()
            .map(|(track, (votes, offset))| Best {
                track,
                votes,
                offset,
            })
            .collect();
        ranked.sort_by(|a, b| b.votes.cmp(&a.votes).then(a.track.cmp(&b.track)));
        ranked
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A little tune: two voices of pentatonic notes with harmonics, seeded, at `rate`, stereo.
    pub fn song(seed: u64, secs: u32, rate: u32) -> Vec<f32> {
        let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut next = move || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as u32
        };
        let scale = [0.0f32, 2.0, 4.0, 7.0, 9.0, 12.0, 14.0];
        let note_len = rate as usize / 4;
        let notes = secs as usize * 4;
        let mut out = Vec::with_capacity(secs as usize * rate as usize * 2);
        for _ in 0..notes {
            let a = 220.0 * 2f32.powf(scale[(next() % 7) as usize] / 12.0);
            let b = 110.0 * 2f32.powf(scale[(next() % 7) as usize] / 12.0);
            for i in 0..note_len {
                let t = i as f32 / rate as f32;
                let env = (-3.0 * t).exp();
                let v = env
                    * ((std::f32::consts::TAU * a * t).sin()
                        + 0.5 * (std::f32::consts::TAU * 2.0 * a * t).sin()
                        + 0.3 * (std::f32::consts::TAU * 3.0 * a * t).sin())
                    * 0.3
                    + 0.25 * (std::f32::consts::TAU * b * t).sin();
                out.push(v);
                out.push(v);
            }
        }
        out
    }

    fn prints(samples: &[f32], rate: u32) -> Vec<(u32, u32)> {
        hashes(&to_mono_8k(samples, 2, rate))
    }

    fn best_of(clip: &[(u32, u32)], tracks: &[&[(u32, u32)]]) -> Option<Best> {
        let mut idx = ClipIndex::new(clip);
        for (i, t) in tracks.iter().enumerate() {
            idx.vote(i as u32, t.iter().copied());
        }
        idx.best()
    }

    #[test]
    fn resampling_keeps_length_and_tone() {
        let s = song(1, 4, 44_100);
        let m = to_mono_8k(&s, 2, 44_100);
        assert!((m.len() as i64 - 4 * 8000).abs() < 8);
        assert!(m.iter().any(|v| v.abs() > 0.1));
    }

    #[test]
    fn a_clip_from_the_middle_finds_its_song_and_place() {
        let a = song(7, 90, 44_100);
        let b = song(8, 90, 44_100);
        let (pa, pb) = (prints(&a, 44_100), prints(&b, 44_100));
        assert!(pa.len() > 2000, "enough landmarks: {}", pa.len());
        // 12 s starting 31.3 s in, off the library's frame grid, at another sample rate.
        let start = (31.3 * 44_100.0) as usize * 2;
        let clip_44 = &a[start..start + 12 * 44_100 * 2];
        let hit = best_of(&prints(clip_44, 44_100), &[&pb, &pa]).expect("a match");
        assert_eq!(hit.track, 1);
        let at = hit.offset as f32 / frames_per_second();
        assert!((at - 31.3).abs() < 0.3, "clip starts at {at}");
    }

    #[test]
    fn a_song_that_is_not_in_the_library_matches_nothing() {
        let a = song(7, 60, 44_100);
        let b = song(8, 60, 44_100);
        let other = song(9, 20, 44_100);
        assert!(best_of(&prints(&other, 44_100), &[&prints(&a, 44_100), &prints(&b, 44_100)]).is_none());
    }

    #[test]
    fn volume_and_noise_do_not_stop_a_match() {
        let a = song(11, 60, 44_100);
        let pa = prints(&a, 44_100);
        let pb = prints(&song(12, 60, 44_100), 44_100);
        let start = 20 * 44_100 * 2;
        let mut x = 12345u32;
        let clip: Vec<f32> = a[start..start + 10 * 44_100 * 2]
            .iter()
            .map(|v| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                v * 0.4 + ((x >> 16) as f32 / 65536.0 - 0.5) * 0.02
            })
            .collect();
        let hit = best_of(&prints(&clip, 44_100), &[&pb, &pa]).expect("a match");
        assert_eq!(hit.track, 1);
    }

    #[test]
    fn silence_has_no_landmarks() {
        assert!(hashes(&vec![0.0; 80_000]).is_empty());
    }
}
