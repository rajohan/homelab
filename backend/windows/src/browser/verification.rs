use super::{page::Result, surface};
use crate::installation;
use std::{
    io::Write,
    process::{Child, Command, Stdio},
};
use uuid::Uuid;
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::EnableWindow};
pub struct Verification {
    pub id: Uuid,
    pages: HWND,
    controls: HWND,
    sites: HWND,
    child: Child,
}
impl Verification {
    pub fn open(window: &super::window::Window, id: Uuid) -> Result<Self> {
        let (pages, sites, controls) = (window.pages, window.sites, window.controls);
        let exe = installation::package_file("mira-computer-desktop.exe")?;
        surface::mark_slot(pages, id)?;
        let spawn = Command::new(&exe)
            .current_dir(exe.parent().ok_or("Invalid installation")?)
            .arg("--browser-verification")
            .arg(id.to_string())
            .arg((pages.0 as isize).to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawn {
            Ok(child) => {
                unsafe {
                    let _ = EnableWindow(sites, false);
                    let _ = EnableWindow(controls, false);
                }
                Ok(Self {
                    id,
                    pages,
                    child,
                    sites,
                    controls,
                })
            }
            Err(e) => {
                surface::unmark_slot(pages, id);
                Err(e.into())
            }
        }
    }
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}
impl Drop for Verification {
    fn drop(&mut self) {
        surface::unmark_slot(self.pages, self.id);
        if let Some(mut input) = self.child.stdin.take() {
            let _ = input.write_all(b"cancel\n");
        }
        let _ = self.child.try_wait();
        unsafe {
            let _ = EnableWindow(self.sites, true);
            let _ = EnableWindow(self.controls, true);
        }
    }
}
