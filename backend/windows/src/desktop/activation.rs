//! Forward a second interactive launch to the window that owns this installation.
use std::{io, ptr::null};
use windows::core::w;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const OPEN_EXISTING: u32 = WM_APP + 3;
pub(super) const MAIN_CLASS: windows::core::PCWSTR = w!("Homelab.Desktop.Main");

pub(super) fn open_existing() -> io::Result<()> {
    // The first process can own the instance mutex before it creates its window.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        unsafe {
            let hwnd = FindWindowW(MAIN_CLASS.as_ptr(), null());
            let mut pid = 0;
            if !hwnd.is_null()
                && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && crate::browser::surface::installed_desktop(pid).is_ok()
            {
                AllowSetForegroundWindow(pid);
                if PostMessageW(hwnd, OPEN_EXISTING, 0, 0) != 0 {
                    return Ok(());
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "The running Homelab window could not be reached in this Windows session.",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
