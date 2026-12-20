//! The Windows master volume (the same one the volume keys change), as a fraction 0..1.
#![cfg(windows)]

use windows::core::Result;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

fn with_com<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let result = f();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

unsafe fn endpoint() -> Result<IAudioEndpointVolume> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    device.Activate(CLSCTX_ALL, None)
}

pub fn get() -> Option<f32> {
    with_com(|| unsafe { endpoint()?.GetMasterVolumeLevelScalar() }).ok()
}

pub fn set(level: f32) {
    let _ = with_com(|| unsafe {
        endpoint()?.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null())
    });
}
