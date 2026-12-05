//! Trusted local React dialog shared by update, connection and consent prompts.
use std::{
    cell::{Cell, RefCell},
    error::Error,
    path::Path,
    rc::Rc,
};

use serde_json::Value;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::*, ProcessFailedEventHandler,
    WebMessageReceivedEventHandler,
};
use webview2_windows::{
    Win32::Foundation::E_POINTER,
    core::{Interface, Result as ComResult},
};
use windows::Win32::Foundation::{HWND, RECT};

use crate::view::{self, Surface, string, wide};

const ORIGIN: &str = "https://homelab-dialog.invalid";
const PAGE: &str = "https://homelab-dialog.invalid/index.html";

struct State {
    ready: Cell<bool>,
    presented: Cell<bool>,
    visible: Cell<bool>,
    failed: Cell<bool>,
    message: RefCell<String>,
}

pub struct LocalDialog {
    surface: Surface,
    state: Rc<State>,
}

impl LocalDialog {
    pub fn create(
        parent: HWND,
        profile: &Path,
        on_decision: impl Fn(String) + 'static,
        on_unavailable: impl Fn() + 'static,
    ) -> Result<Self, Box<dyn Error>> {
        let env = Surface::environment(None, profile, None)?;
        let surface = Surface::new(parent, &env, None)?;
        view::packaged(&surface, ORIGIN, "dialog.css")?;
        let state = Rc::new(State {
            ready: Cell::new(false),
            presented: Cell::new(false),
            visible: Cell::new(false),
            failed: Cell::new(false),
            message: RefCell::new("null".into()),
        });
        let observing = state.clone();
        let failing = state.clone();
        let controller = surface.controller.clone();
        let mut token = 0;
        unsafe {
            controller
                .cast::<ICoreWebView2Controller2>()?
                .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR::default())?;
            surface.controller.SetIsVisible(false)?;
            surface.core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    if !failing.failed.replace(true) {
                        failing.ready.set(false);
                        on_unavailable();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            surface.core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |core, args| {
                    let core = core.ok_or(E_POINTER)?;
                    let args = args.ok_or(E_POINTER)?;
                    if observing.failed.get()
                        || string(|p| args.Source(p))? != PAGE
                        || string(|p| core.Source(p))? != PAGE
                    {
                        return Ok(());
                    }
                    let action = string(|p| args.TryGetWebMessageAsString(p))?;
                    if action == "ready" {
                        observing.ready.set(true);
                        observing.presented.set(true);
                        core.PostWebMessageAsJson(&wide(&observing.message.borrow()))?;
                        if observing.visible.get() {
                            controller
                                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
                        }
                    } else if observing.ready.get()
                        && observing.visible.get()
                        && homelab_browser::wire::packaged::Decision::accepts(&action)
                    {
                        on_decision(action);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            surface.core.Navigate(&wide(PAGE))?;
        }
        Ok(Self { surface, state })
    }

    pub fn present(&self, state: &Value) -> ComResult<()> {
        serde_json::from_value::<Option<homelab_browser::wire::packaged::Dialog>>(
            state.clone(),
        )
        .map_err(|_| {
            webview2_windows::core::Error::from_hresult(
                webview2_windows::Win32::Foundation::E_INVALIDARG,
            )
        })?;
        let message = state.to_string();
        self.state.message.replace(message.clone());
        if self.is_ready() {
            unsafe {
                self.surface.core.PostWebMessageAsJson(&wide(&message))?;
            }
        }
        Ok(())
    }
    pub fn resize(&self, bounds: RECT) -> ComResult<()> {
        self.surface.set_bounds(bounds)
    }
    pub fn show(&self, visible: bool) -> ComResult<()> {
        unsafe {
            self.surface.controller.SetIsVisible(visible)?;
        }
        let previously_visible = self.state.visible.replace(visible);
        if visible && !previously_visible && self.is_ready() {
            unsafe {
                self.surface
                    .controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
            }
        }
        Ok(())
    }
    pub fn has_presented(&self) -> bool {
        self.state.presented.get()
    }
    pub fn is_ready(&self) -> bool {
        self.state.ready.get() && !self.state.failed.get()
    }
}
