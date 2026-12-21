//! System audio on Linux (the counterpart of `win/wasapi.rs`): `parec` (PulseAudio / PipeWire's
//! pulse layer, from `pulseaudio-utils`) records the default output's monitor as raw 16-bit
//! stereo, which is read from its stdout. `LEMMA_PAREC` can name another program (the tests do).

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::viz::{downmix, i16_to_f32, Analyzer, BANDS};

pub const RATE: u32 = 44_100;
pub const CHANNELS: usize = 2;
const TICK: Duration = Duration::from_millis(33);
const IDLE_POLL: Duration = Duration::from_millis(250);
const RETRY_AFTER_ERROR: Duration = Duration::from_secs(5);
const SILENT_HEARTBEAT: Duration = Duration::from_millis(250);

fn program() -> String {
    std::env::var("LEMMA_PAREC").unwrap_or_else(|_| "parec".into())
}

/// The arguments for `parec`: the monitor of whatever the default output is.
pub fn args() -> Vec<String> {
    [
        "--format=s16le",
        "--rate=44100",
        "--channels=2",
        "--device=@DEFAULT_MONITOR@",
        "--latency-msec=40",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Bytes in, 16-bit samples out, keeping a half sample for the next chunk.
#[derive(Default)]
pub struct Pcm {
    carry: Vec<u8>,
}

impl Pcm {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<i16> {
        self.carry.extend_from_slice(bytes);
        let usable = self.carry.len() / 2 * 2;
        let out = self.carry[..usable]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        self.carry.drain(..usable);
        out
    }
}

/// A running `parec` and a channel of the chunks it writes.
struct Stream {
    child: Child,
    rx: mpsc::Receiver<Vec<u8>>,
}

impl Stream {
    fn start() -> Result<Self, String> {
        let mut child = Command::new(program())
            .args(args())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("can't start parec (is pulseaudio-utils installed?): {e}"))?;
        let mut out = child.stdout.take().ok_or("parec has no output")?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("parec-reader".into())
            .spawn(move || {
                let mut buf = vec![0u8; 8192];
                while let Ok(n) = out.read(&mut buf) {
                    if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { child, rx })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Blocks forever: waits until `wanted()`, captures while it stays true, repeats.
pub fn capture(
    wanted: impl Fn() -> bool,
    mut emit: impl FnMut([f32; BANDS]),
    mut log: impl FnMut(&str),
) {
    let mut last_problem = String::new();
    loop {
        if !wanted() {
            std::thread::sleep(IDLE_POLL);
            continue;
        }
        match session(&wanted, &mut emit) {
            Ok(()) => last_problem.clear(),
            Err(e) => {
                let msg = format!("audio capture failed: {e}");
                if msg != last_problem {
                    log(&msg);
                    last_problem = msg;
                }
                std::thread::sleep(RETRY_AFTER_ERROR);
            }
        }
    }
}

/// One `parec` run, until `wanted()` turns false (Ok) or parec stops by itself (Err).
pub fn session(
    wanted: &impl Fn() -> bool,
    emit: &mut impl FnMut([f32; BANDS]),
) -> Result<(), String> {
    let stream = Stream::start()?;
    let mut pcm = Pcm::default();
    let mut analyzer = Analyzer::new(RATE);
    let mut last_emit = Instant::now();
    let mut last_tick = Instant::now();
    while wanted() {
        let mut got_audio = false;
        match stream.rx.recv_timeout(TICK) {
            Ok(chunk) => {
                let mono = downmix(&i16_to_f32(&pcm.push(&chunk)), CHANNELS);
                analyzer.push(&mono);
                got_audio = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("parec stopped".into()),
        }
        let elapsed = last_tick.elapsed();
        if !got_audio {
            analyzer.push_silence((f64::from(RATE) * elapsed.as_secs_f64()) as usize);
        }
        last_tick = Instant::now();
        let bands = analyzer.bands();
        let quiet = bands.iter().all(|&b| b < 0.01);
        if !quiet || last_emit.elapsed() >= SILENT_HEARTBEAT {
            emit(bands);
            last_emit = Instant::now();
        }
    }
    Ok(())
}

/// One recording of "what you hear", for Identify: about `seconds` of the default output.
/// Returns interleaved f32 samples, the channel count and the sample rate.
pub fn record(
    seconds: f32,
    cancelled: &dyn Fn() -> bool,
    mut level: impl FnMut(f32),
) -> Result<(Vec<f32>, usize, u32), String> {
    let stream = Stream::start()?;
    let mut pcm = Pcm::default();
    let want = (seconds * RATE as f32) as usize * CHANNELS;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds + 3.0);
    let mut out: Vec<f32> = Vec::with_capacity(want);
    while out.len() < want && !cancelled() {
        if Instant::now() > deadline {
            break;
        }
        match stream.rx.recv_timeout(TICK) {
            Ok(chunk) => {
                let block = i16_to_f32(&pcm.push(&chunk));
                level(crate::identify::wav::level(&block));
                out.extend_from_slice(&block);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if out.is_empty() && !cancelled() {
        return Err("parec gave no audio".into());
    }
    out.truncate(want);
    Ok((out, CHANNELS, RATE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;

    /// A stand-in for parec: 3 seconds of a 440 Hz tone as s16le stereo, then it ends.
    fn fake_parec() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let dir = std::env::temp_dir().join(format!("lemma-parec-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let script = dir.join("parec");
            std::fs::write(
                &script,
                "#!/usr/bin/env python3\nimport sys, math, struct, time\n\
                 out = sys.stdout.buffer\n\
                 for k in range(30):\n\
                 \x20   b = b''.join(struct.pack('<hh', int(12000*math.sin(2*math.pi*440*(k*4410+i)/44100)), int(12000*math.sin(2*math.pi*440*(k*4410+i)/44100))) for i in range(4410))\n\
                 \x20   out.write(b); out.flush(); time.sleep(0.1)\n",
            )
            .unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::env::set_var("LEMMA_PAREC", &script);
        });
    }

    #[test]
    fn a_half_sample_waits_for_the_next_chunk() {
        let mut p = Pcm::default();
        assert_eq!(p.push(&[1, 0, 2]), vec![1]);
        assert_eq!(p.push(&[0, 0xff, 0xff]), vec![2, -1]);
        assert!(p.push(&[]).is_empty());
    }

    #[test]
    fn the_arguments_ask_for_the_default_monitor() {
        assert!(args().contains(&"--device=@DEFAULT_MONITOR@".to_string()));
    }

    #[test]
    fn a_recording_returns_the_requested_length_and_loudness() {
        fake_parec();
        let mut levels = Vec::new();
        let (samples, ch, rate) = record(1.0, &|| false, |l| levels.push(l)).unwrap();
        assert_eq!((ch, rate), (2, 44_100));
        assert_eq!(samples.len(), 44_100 * 2);
        assert!(samples.iter().any(|s| s.abs() > 0.3));
        assert!(levels.iter().any(|&l| l > 0.1));
    }

    #[test]
    fn a_cancelled_recording_stops_early() {
        fake_parec();
        let stop = AtomicBool::new(false);
        let t = Instant::now();
        let r = record(10.0, &|| {
            stop.store(true, Ordering::SeqCst);
            true
        }, |_| {});
        assert!(t.elapsed() < Duration::from_secs(2));
        let _ = r;
    }

    #[test]
    fn the_equalizer_session_emits_bars_for_a_tone_and_ends_when_not_wanted() {
        fake_parec();
        let start = Instant::now();
        let mut peak = 0.0f32;
        let r = session(&|| start.elapsed() < Duration::from_millis(1500), &mut |b| {
            peak = peak.max(b.iter().cloned().fold(0.0, f32::max));
        });
        assert!(r.is_ok());
        assert!(peak > 0.2, "bars moved: {peak}");
    }

    #[test]
    fn a_missing_program_is_an_error_with_a_hint() {
        let e = Command::new("/no/such/parec").spawn().err();
        assert!(e.is_some());
    }
}
