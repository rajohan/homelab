use super::page::Result;
use crate::view::{Surface, packaged, string, wide};
use serde_json::Value;
use std::{cell::Cell, rc::Rc, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, WebMessageReceivedEventHandler};
use windows::{
    Win32::Foundation::{E_POINTER, HWND},
    core::Interface,
};
const ORIGIN: &str = "https://homelab-browser-chrome.invalid";
const PAGE: &str = "https://homelab-browser-chrome.invalid/index.html";
pub struct Chrome {
    pub view: Surface,
    pub ready: Rc<Cell<bool>>,
    pub height: Rc<Cell<i32>>,
    pub commands: mpsc::Receiver<Value>,
    last: String,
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
        unsafe {
            view.controller.SetBounds(super::window::bounds(host)?)?;
        }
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
                    if let Ok(data) = serde_json::from_str::<Value>(&s) {
                        if data.get("ready").is_some() {
                            r.set(true);
                        } else if let Some(n) =
                            data["height"].as_i64().filter(|n| (1..=240).contains(n))
                        {
                            h.set(n as i32);
                        } else if let Some(command) =
                            data.get("command").filter(|v| v.is_object())
                        {
                            let _ = tx.send(command.clone());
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
            last: String::new(),
        })
    }
    pub fn render(&mut self, data: &Value) -> Result<()> {
        if !self.ready.get() {
            return Ok(());
        }
        let json = data.to_string();
        if self.last != json {
            unsafe { self.view.core.PostWebMessageAsJson(&wide(&json)) }?;
            self.last = json;
        }
        Ok(())
    }
}
