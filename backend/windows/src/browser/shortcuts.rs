use super::page::Result;
use crate::view::Surface;
use std::sync::mpsc;
use uuid::Uuid;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};
#[derive(Clone, Copy)]
pub enum Key {
    Address,
    Zoom(f64),
    Action(&'static str),
    Cycle(isize),
    Number(usize),
}
pub fn listen(
    view: &Surface,
    tab: Option<Uuid>,
    tx: mpsc::Sender<(Option<Uuid>, Key)>,
) -> Result<()> {
    let mut t = 0;
    unsafe {
        view.controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, event| {
                let Some(e) = event else { return Ok(()) };
                let mut kind = Default::default();
                e.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0;
                e.VirtualKey(&mut key)?;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let action = match (ctrl, alt, shift, key) {
                    (true, false, false, 0x4c) | (false, true, false, 0x44) => {
                        Key::Address
                    }
                    (true, false, _, 0xbb | 0x6b) => Key::Zoom(1.2),
                    (true, false, _, 0xbd | 0x6d) => Key::Zoom(1. / 1.2),
                    (true, false, _, 0x30 | 0x60) => Key::Zoom(0.),
                    (true, false, true, 0x4d) => Key::Action("deviceToolbar"),
                    (true, false, false, 0x4a) => Key::Action("downloads"),
                    (false, false, false, 0x7b) => Key::Action("devtools"),
                    (true, false, false, 0x54) => Key::Action("open"),
                    (true, false, false, 0x57) => Key::Action("close"),
                    (false, true, false, 0x25) => Key::Action("back"),
                    (false, true, false, 0x27) => Key::Action("forward"),
                    (true, false, false, 0x52) | (false, false, false, 0x74) => {
                        Key::Action("reload")
                    }
                    // Ctrl+Shift+R, Ctrl+F5 and Shift+F5 load the page anew from the network.
                    (true, false, true, 0x52)
                    | (true, false, false, 0x74)
                    | (false, false, true, 0x74) => Key::Action("refresh"),
                    (true, false, back, 9) => Key::Cycle(if back { -1 } else { 1 }),
                    (true, false, false, 0x31..=0x39) => {
                        Key::Number((key - 0x31) as usize)
                    }
                    _ => return Ok(()),
                };
                if tx.send((tab, action)).is_ok() {
                    e.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut t,
        )?;
    }
    Ok(())
}
