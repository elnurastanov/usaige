//! The few Windows things Tauri doesn't expose: the tray icon size, the taskbar's light/dark mode, the window in
//! front and rounded window corners.

use std::ffi::c_void;

use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, SM_CXSMICON,
};

/// The notification area's icon size in pixels (16 at 100 % scaling, 20 at 125 %, 24 at 150 %, 32 at 200 %). An icon
/// of exactly this size is shown as is; any other size is resampled and looks blurry.
pub fn tray_icon_size() -> usize {
    match unsafe { GetSystemMetrics(SM_CXSMICON) } {
        size @ 12..=64 => size as usize,
        _ => 16,
    }
}

/// Whether the taskbar is light (Settings → Personalization → Colors → "Choose your default Windows mode").
/// Dark when unknown: the Windows default.
pub fn light_taskbar() -> bool {
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let name: Vec<u16> = "SystemUsesLightTheme\0".encode_utf16().collect();
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && value != 0
}

/// Windows 11: rounds the window's corners, with the system's thin border and shadow, like Windows' own flyouts. A
/// borderless window has square corners unless it asks. Windows 10 has no rounded corners and ignores this.
pub fn round_corners(hwnd: *mut c_void) {
    let preference = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&preference as *const i32).cast(),
            std::mem::size_of_val(&preference) as u32,
        );
    }
}

/// Whether `hwnd` is the window in front (the one the user last clicked or switched to).
pub fn is_foreground(hwnd: *mut c_void) -> bool {
    !hwnd.is_null() && unsafe { GetForegroundWindow() } == hwnd
}
