use super::page::Result;
use crate::view::{Surface, packaged, string, wide};
use homelab_browser::wire::packaged::{ChromeMessage, ChromeState};
use serde_json::Value;
use std::{cell::Cell, rc::Rc, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, WebMessageReceivedEventHandler};
use webview2_windows::{Win32::Foundation::E_POINTER, core::Interface};
use windows::Win32::Foundation::HWND;
const ORIGIN: &str = "https://homelab-browser-chrome.invalid";
const PAGE: &str = "https://homelab-browser-chrome.invalid/index.html";
pub struct Chrome {
    pub view: Surface,
    ready: Rc<Cell<bool>>,
    pub height: Rc<Cell<i32>>,
    pub commands: mpsc::Receiver<Value>,
    last: Option<ChromeState>,
}
impl Chrome {
    pub fn new(host: HWND, env: &ICoreWebView2Environment) -> Result<Self> {
        let view = Surface::new(host, env, Some("HomelabBrowserControls"))?;
        unsafe {
            view.controller
                .cast::<ICoreWebView2Controller2>()?
                .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 20,
                    G: 25,
                    B: 33,
                })?;
            view.controller
                .cast::<ICoreWebView2Controller4>()?
                .SetAllowExternalDrop(false)?;
        }
        view.set_bounds(super::window::bounds(host)?)?;
        packaged(&view, ORIGIN, "chrome.css")?;
        let (tx, commands) = mpsc::channel();
        let ready = Rc::new(Cell::new(false));
        let height = Rc::new(Cell::new(92));
        let (r, h) = (ready.clone(), height.clone());
        let mut t = 0;
        unsafe {
            view.core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |core, e| {
                    let Some(e) = e else { return Ok(()) };
                    if string(|p| e.Source(p))? != PAGE
                        || string(|p| core.as_ref().ok_or(E_POINTER)?.Source(p))? != PAGE
                    {
                        return Ok(());
                    }
                    let s = string(|p| e.WebMessageAsJson(p))?;
                    if s.len() > 16500 {
                        return Ok(());
                    }
                    if let Ok(data) = serde_json::from_str::<ChromeMessage>(&s) {
                        match data {
                            ChromeMessage::Ready { .. } => r.set(true),
                            ChromeMessage::Height { height } => h.set(height.0 as i32),
                            ChromeMessage::Command { command } if command.valid() => {
                                let _ = tx.send(serde_json::json!(command));
                            }
                            _ => {}
                        }
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            view.core.Navigate(&wide(PAGE))?;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !ready.get() {
            if std::time::Instant::now() >= deadline || !super::pump() {
                return Err("Packaged browser controls did not start.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        Ok(Self {
            view,
            ready,
            height,
            commands,
            last: None,
        })
    }
    pub fn render(&mut self, data: ChromeState) -> Result<()> {
        // A newly loaded toolbar needs its first snapshot even when the tabs are unchanged.
        if self.ready.replace(false) || self.last.as_ref() != Some(&data) {
            let json = serde_json::to_string(&data)?;
            unsafe { self.view.core.PostWebMessageAsJson(&wide(&json)) }?;
            self.last = Some(data);
        }
        Ok(())
    }
}
