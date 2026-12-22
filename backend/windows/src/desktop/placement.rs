//! Only the main window owns this preference. Keep logical dimensions, never
//! minimized coordinates or an absolute location on a possibly missing monitor.
use crate::{frame, installation};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[derive(Deserialize, Serialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Size {
    width: i32,
    height: i32,
    pub maximized: bool,
}

impl Default for Size {
    fn default() -> Self {
        // Room for all 16 navigation links, the app header and the native frame.
        Self {
            width: 1360,
            height: 940,
            maximized: false,
        }
    }
}

impl Size {
    fn valid(&self) -> bool {
        (640..=32768).contains(&self.width) && (520..=32768).contains(&self.height)
    }

    pub fn bounds(&self) -> RECT {
        frame::initial_bounds(self.width, self.height)
    }
}

fn path() -> Option<PathBuf> {
    let file = installation::data_directory().ok()?.join("window.json");
    installation::local_path(&file, true).ok()?;
    Some(file)
}

fn read() -> Option<Size> {
    let mut bytes = Vec::new();
    File::open(path()?)
        .ok()?
        .take(257)
        .read_to_end(&mut bytes)
        .ok()?;
    let size: Size = serde_json::from_slice(&bytes).ok()?;
    (bytes.len() <= 256 && size.valid()).then_some(size)
}

pub(super) fn load() -> Size {
    read().unwrap_or_default()
}

fn measure(window: HWND) -> Option<Size> {
    // Only a visible dashboard has geometry to save. Windows reports a
    // minimized window without saying whether it used to be maximized.
    if unsafe {
        GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW == 0
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
    } {
        return None;
    }
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(window, &mut placement) } == 0 {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(window) } as i32;
    if dpi == 0 {
        return None;
    }
    let normal = placement.rcNormalPosition;
    let logical = |pixels: i32| (pixels * 96 + dpi / 2) / dpi;
    let size = Size {
        width: logical(normal.right - normal.left),
        height: logical(normal.bottom - normal.top),
        maximized: placement.showCmd == SW_SHOWMAXIMIZED as u32,
    };
    size.valid().then_some(size)
}

// A read-only or damaged preferences directory must not prevent launch or exit.
pub(super) fn remember(window: HWND) -> Option<()> {
    let size = measure(window)?;
    let path = path()?;
    if read().as_ref() == Some(&size) {
        return Some(());
    }
    let mut file = tempfile::NamedTempFile::new_in(path.parent()?).ok()?;
    serde_json::to_writer(&mut file, &size).ok()?;
    file.persist(path).ok()?;
    Some(())
}
