//! System audio capture for the equalizer (WASAPI loopback: "what you hear"). Windows only.
//!
//! Runs only while `wanted()` is true (island visible and playing), so it costs nothing otherwise.
//! Follows the default playback device: if the device changes or disappears it reconnects.

use std::time::{Duration, Instant};

use windows::core::{Error, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use crate::viz::{downmix, i16_to_f32, Analyzer, BANDS};

/// How often audio is read and the bars updated (about 40 times a second).
const TICK: Duration = Duration::from_millis(25);
const IDLE_POLL: Duration = Duration::from_millis(250);
const RETRY_AFTER_ERROR: Duration = Duration::from_secs(2);
const DEVICE_CHECK: Duration = Duration::from_secs(5);
/// While the audio is silent, still tell the UI now and then that capture is alive.
const SILENT_HEARTBEAT: Duration = Duration::from_millis(250);

/// Blocks forever: waits until `wanted()`, captures while it stays true, repeats.
/// `emit` gets the bar levels; `log` gets one line per new problem.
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
        // COM must be initialised on every thread that uses it.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let result = unsafe { session(&wanted, &mut emit) };
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
        match result {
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

unsafe fn default_device_id(enumerator: &IMMDeviceEnumerator) -> Result<String> {
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let raw = device.GetId()?;
    let id = raw.to_string().unwrap_or_default();
    CoTaskMemFree(Some(raw.0 as *const _));
    Ok(id)
}

/// One capture session on the current default device. Returns Ok when `wanted()` turns false or
/// the default device changed (the caller starts a new session), Err when something broke.
unsafe fn session(wanted: &impl Fn() -> bool, emit: &mut impl FnMut([f32; BANDS])) -> Result<()> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device_id = default_device_id(&enumerator)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let fmt = client.GetMixFormat()?;
    let rate = (*fmt).nSamplesPerSec;
    let channels = ((*fmt).nChannels as usize).max(1);
    let bits = (*fmt).wBitsPerSample;
    // Loopback in shared mode delivers the engine's mix format: 32-bit float on practically every system.
    let init = if bits == 32 || bits == 16 {
        // 100 ms buffer, in 100-nanosecond units
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            fmt,
            None,
        )
    } else {
        Err(Error::from(E_FAIL))
    };
    CoTaskMemFree(Some(fmt as *const _));
    init?;

    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    let result = read_loop(
        wanted,
        emit,
        &enumerator,
        &device_id,
        &capture,
        rate,
        channels,
        bits,
    );
    let _ = client.Stop();
    result
}

#[allow(clippy::too_many_arguments)]
unsafe fn read_loop(
    wanted: &impl Fn() -> bool,
    emit: &mut impl FnMut([f32; BANDS]),
    enumerator: &IMMDeviceEnumerator,
    device_id: &str,
    capture: &IAudioCaptureClient,
    rate: u32,
    channels: usize,
    bits: u16,
) -> Result<()> {
    let mut analyzer = Analyzer::new(rate);
    let mut last_tick = Instant::now();
    let mut last_emit = Instant::now();
    let mut next_device_check = Instant::now() + DEVICE_CHECK;

    while wanted() {
        std::thread::sleep(TICK);

        let mut got_audio = false;
        while capture.GetNextPacketSize()? > 0 {
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let n = frames as usize * channels;
            let silent = data.is_null() || (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
            let mono = if silent {
                vec![0.0; frames as usize]
            } else if bits == 32 {
                downmix(std::slice::from_raw_parts(data as *const f32, n), channels)
            } else {
                downmix(
                    &i16_to_f32(std::slice::from_raw_parts(data as *const i16, n)),
                    channels,
                )
            };
            capture.ReleaseBuffer(frames)?;
            analyzer.push(&mono);
            got_audio = true;
        }

        let elapsed = last_tick.elapsed();
        last_tick = Instant::now();
        if !got_audio {
            // No packets while nothing plays: let the bars fall instead of freezing.
            analyzer.push_silence((rate as f64 * elapsed.as_secs_f64()) as usize);
        }

        let bands = analyzer.bands();
        let quiet = bands.iter().all(|&b| b < 0.01);
        if !quiet || last_emit.elapsed() >= SILENT_HEARTBEAT {
            emit(bands);
            last_emit = Instant::now();
        }

        if Instant::now() >= next_device_check {
            next_device_check = Instant::now() + DEVICE_CHECK;
            if default_device_id(enumerator).map_or(false, |id| id != device_id) {
                return Ok(()); // the default output changed: reconnect to the new one
            }
        }
    }
    Ok(())
}

/// One recording of "what you hear", for the Identify island: about `seconds` of audio from the
/// default playback device. Returns interleaved f32 samples, the channel count and the sample rate.
/// `cancelled` ends it early; `level` gets the loudness (0..1) of each block, for the rings.
pub fn record(
    seconds: f32,
    cancelled: &dyn Fn() -> bool,
    mut level: impl FnMut(f32),
) -> Result<(Vec<f32>, usize, u32)> {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let result = unsafe { record_session(seconds, cancelled, &mut level) };
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

unsafe fn record_session(
    seconds: f32,
    cancelled: &dyn Fn() -> bool,
    level: &mut impl FnMut(f32),
) -> Result<(Vec<f32>, usize, u32)> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let fmt = client.GetMixFormat()?;
    let rate = (*fmt).nSamplesPerSec;
    let channels = ((*fmt).nChannels as usize).max(1);
    let bits = (*fmt).wBitsPerSample;
    let init = if bits == 32 || bits == 16 {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            fmt,
            None,
        )
    } else {
        Err(Error::from(E_FAIL))
    };
    CoTaskMemFree(Some(fmt as *const _));
    init?;

    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds);
    let mut out: Vec<f32> = Vec::with_capacity(rate as usize * channels * seconds.ceil() as usize);
    let mut outcome = Ok(());
    'outer: while Instant::now() < deadline && !cancelled() {
        std::thread::sleep(TICK);
        loop {
            let size = match capture.GetNextPacketSize() {
                Ok(n) => n,
                Err(e) => {
                    outcome = Err(e);
                    break 'outer;
                }
            };
            if size == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if let Err(e) = capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                outcome = Err(e);
                break 'outer;
            }
            let n = frames as usize * channels;
            let silent = data.is_null() || (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
            let block: Vec<f32> = if silent {
                vec![0.0; n]
            } else if bits == 32 {
                std::slice::from_raw_parts(data as *const f32, n).to_vec()
            } else {
                i16_to_f32(std::slice::from_raw_parts(data as *const i16, n))
            };
            let _ = capture.ReleaseBuffer(frames);
            level(crate::identify::wav::level(&block));
            out.extend_from_slice(&block);
        }
    }
    let _ = client.Stop();
    outcome?;
    Ok((out, channels, rate))
}
