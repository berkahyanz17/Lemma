//! Small Win32 helpers for the overlay window. No Tauri types in here.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SendInput, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MOD_NOREPEAT, VIRTUAL_KEY, VK_VOLUME_DOWN, VK_VOLUME_UP,
};
use windows::Win32::UI::Shell::SHQueryUserNotificationState;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, GWL_EXSTYLE,
    MSG, WM_HOTKEY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Cursor position relative to the window's top-left corner, in logical px.
/// Read straight from Win32, so the overlay thread never waits on the UI thread.
pub fn cursor_in_window(hwnd: isize) -> Option<(f64, f64)> {
    unsafe {
        let hwnd = HWND(hwnd as _);
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).ok()?;
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
        Some((
            f64::from(cursor.x - rect.left) / scale,
            f64::from(cursor.y - rect.top) / scale,
        ))
    }
}

/// Make the window a non-activating tool window: clicking it never steals focus
/// from the game or editor underneath, and it stays out of Alt-Tab.
pub fn apply_overlay_styles(hwnd: isize) {
    unsafe {
        let hwnd = HWND(hwnd as _);
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let add = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, current | add);
    }
}

/// Let the overlay take keyboard focus (for the VLC password field) or go back to never taking it.
pub fn set_focusable(hwnd: isize, on: bool) {
    unsafe {
        let hwnd = HWND(hwnd as _);
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_NOACTIVATE.0 as isize;
        let next = if on { current & !flag } else { current | flag };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
    }
}

/// True while a fullscreen app, a Direct3D fullscreen game or presentation mode
/// is in the foreground.
pub fn fullscreen_app_running() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            // QUNS_BUSY = 2, QUNS_RUNNING_D3D_FULL_SCREEN = 3, QUNS_PRESENTATION_MODE = 4
            Ok(state) => matches!(state.0, 2 | 3 | 4),
            Err(_) => false,
        }
    }
}

/// Press the system volume keys `steps` times (positive = up, negative = down; at most 5 per call).
/// Windows applies its own step (2%) and shows its usual volume popup, same as a keyboard's volume keys.
pub fn volume_keys(steps: i32) {
    let key = VIRTUAL_KEY(if steps > 0 {
        VK_VOLUME_UP.0
    } else {
        VK_VOLUME_DOWN.0
    });
    let one = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let mut events = Vec::new();
    for _ in 0..steps.unsigned_abs().min(5) {
        events.push(one(Default::default()));
        events.push(one(KEYEVENTF_KEYUP));
    }
    if !events.is_empty() {
        unsafe {
            SendInput(&events, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

/// Register a global hotkey for the calling thread (its messages arrive in this thread's queue,
/// so the same thread must run `next_hotkey`). `mods` are `hotkeys::MOD_*` bits.
pub fn register_hotkey(id: i32, mods: u32, vk: u32) -> Result<(), String> {
    unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk) }
        .map_err(|e| e.to_string())
}

/// Block until one of this thread's hotkeys is pressed; returns its id. `None` when the message
/// loop ends or fails.
pub fn next_hotkey() -> Option<i32> {
    loop {
        let mut msg = MSG::default();
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            return None;
        }
        if msg.message == WM_HOTKEY {
            return Some(msg.wParam.0 as i32);
        }
    }
}
