use super::{
    page::{Page, Result},
    pump,
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use windows::core::BOOL;
#[derive(Default)]
pub struct Inspector {
    window: Option<(HWND, u32, Uuid)>,
}
fn owns(w: HWND, pid: u32) -> bool {
    let mut id = 0;
    let mut class = [0u16; 64];
    unsafe {
        GetWindowThreadProcessId(w, Some(&mut id)) != 0
            && id == pid
            && IsWindowVisible(w).as_bool()
            && {
                let n = GetClassNameW(w, &mut class);
                n > 0
                    && class[..n as usize]
                        .iter()
                        .copied()
                        .eq("Chrome_WidgetWin_1".encode_utf16())
            }
    }
}
fn visible(pid: u32) -> Result<HashSet<isize>> {
    struct Find(u32, HashSet<isize>);
    let mut find = Find(pid, Default::default());
    unsafe extern "system" fn inspect(w: HWND, data: LPARAM) -> BOOL {
        let f = unsafe { &mut *(data.0 as *mut Find) };
        if owns(w, f.0) {
            f.1.insert(w.0 as isize);
        }
        true.into()
    }
    unsafe { EnumWindows(Some(inspect), LPARAM((&raw mut find) as isize)) }?;
    Ok(find.1)
}
impl Inspector {
    pub fn close(&mut self) -> Result<()> {
        if let Some((window, pid, _)) = self.window.take()
            && owns(window, pid)
        {
            unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }?;
            let until = Instant::now() + Duration::from_secs(2);
            while owns(window, pid) {
                if Instant::now() >= until || !pump() {
                    return Err("Inspector did not close".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Ok(())
    }
    pub fn toggle(&mut self, p: &Page) -> Result<()> {
        let same = self
            .window
            .is_some_and(|(w, pid, id)| id == p.id && owns(w, pid));
        self.close()?;
        if same {
            return Ok(());
        }
        let mut pid = 0;
        unsafe { p.view.core.BrowserProcessId(&mut pid) }?;
        let previous = visible(pid)?;
        let settings = unsafe { p.view.core.Settings() }?;
        unsafe {
            settings.SetAreDevToolsEnabled(true)?;
        }
        let opened = unsafe { p.view.core.OpenDevToolsWindow() };
        unsafe {
            settings.SetAreDevToolsEnabled(false)?;
        }
        opened?;
        let deadline = Instant::now() + Duration::from_millis(3500);
        loop {
            let windows = visible(pid)?;
            let mut new = windows.difference(&previous);
            if let Some(handle) = new.next() {
                if new.next().is_some() {
                    return Err("Inspector identity ambiguous".into());
                }
                let window = HWND(*handle as _);
                // The tools are a window of this app in the taskbar, not of the engine
                // that draws them.
                if let Ok(icon) = unsafe {
                    LoadIconW(
                        Some(GetModuleHandleW(None)?.into()),
                        windows::core::PCWSTR(1usize as _),
                    )
                } {
                    for size in [ICON_SMALL, ICON_BIG] {
                        let _ = unsafe {
                            PostMessageW(
                                Some(window),
                                WM_SETICON,
                                WPARAM(size as usize),
                                LPARAM(icon.0 as isize),
                            )
                        };
                    }
                }
                self.window = Some((window, pid, p.id));
                return Ok(());
            }
            if Instant::now() >= deadline || !pump() {
                return Err("Inspector did not open".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}
