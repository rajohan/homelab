use super::{Event, Events, protocol};
use crate::view::{self, Surface, string, wide};
use std::{cell::Cell, error::Error, io, path::Path, ptr::null_mut, rc::Rc};
use uuid::Uuid;
use webview2_com::{
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
    ProcessFailedEventHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};
use webview2_windows::{
    Win32::Foundation::E_POINTER,
    core::{BOOL, Interface, w},
};
use windows::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::EnableWindow,
    WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_BOTTOM, SWP_HIDEWINDOW, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WS_CHILD, WS_CLIPCHILDREN,
    },
};

// Give the dashboard its own input boundary. A local dialog can leave it visible
// behind the backdrop while Windows disables both mouse and keyboard input to it.
struct PageHost {
    hwnd: windows_sys::Win32::Foundation::HWND,
}
impl PageHost {
    fn new(parent: HWND) -> io::Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC").as_ptr(),
                std::ptr::null(),
                // The transparent dialog is a sibling. Its backdrop blends with
                // these pixels even while input to this dashboard is disabled.
                WS_CHILD | WS_CLIPCHILDREN,
                0,
                0,
                0,
                0,
                parent.0,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self { hwnd })
        }
    }
}
impl Drop for PageHost {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

// Reopening the WebView cannot reuse an outstanding callback's document ID.
fn next_document() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Chat,
    Computers,
    Verification(Uuid),
}

impl Destination {
    pub(super) fn url(self) -> String {
        let root = protocol::DASHBOARD;
        match self {
            Self::Chat => format!("{root}/mira"),
            Self::Computers => format!("{root}/settings?focus=computers#connections"),
            Self::Verification(id) => format!("{root}/browser-verification/{id}"),
        }
    }
}

pub(super) struct Dashboard {
    pub view: Surface,
    host: PageHost,
    serial: Rc<Cell<u64>>,
    verification: Option<String>,
}

impl Dashboard {
    pub fn open(
        parent: HWND,
        directory: &Path,
        destination: Destination,
        attempt: u64,
        events: Events,
    ) -> Result<Self, Box<dyn Error>> {
        let challenge = match destination {
            Destination::Verification(id) => Some(id),
            _ => None,
        };
        let env = Surface::environment(None, &directory.join("WebView2"), None)?;
        let host = PageHost::new(parent)?;
        let view = Surface::new(
            HWND(host.hwnd),
            &env,
            challenge.map(|_| "BrowserVerification"),
        )?;
        let serial = Rc::new(Cell::new(next_document()));
        let url = destination.url();
        let verification = challenge.map(|_| url.clone());
        let core = &view.core;
        let mut token = 0;
        unsafe {
            view.controller
                .cast::<ICoreWebView2Controller2>()?
                .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 0,
                    G: 0,
                    B: 0,
                })?;
            let settings = core.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            let settings: ICoreWebView2Settings4 = settings.cast()?;
            settings.SetIsPasswordAutosaveEnabled(false)?;
            settings.SetIsGeneralAutofillEnabled(false)?;
            let backing = env.clone();
            core.AddWebResourceRequestedFilter(
                &wide("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
            )?;
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, a| {
                    let a = a.ok_or(E_POINTER)?;
                    if !protocol::application(&string(|p| a.Request()?.Uri(p))?) {
                        a.SetResponse(&backing.CreateWebResourceResponse(
                            None,
                            403,
                            &wide("Forbidden"),
                            &wide("Content-Type: text/plain"),
                        )?)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let events_nav = events.clone();
            let counter = serial.clone();
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                    let a = a.ok_or(E_POINTER)?;
                    counter.set(next_document());
                    events_nav.push(Event::Navigating);
                    let uri = string(|p| a.Uri(p))?;
                    if !protocol::application(&uri) {
                        a.SetCancel(true)?;
                        let (mut user, mut redirect) = (BOOL::default(), BOOL::default());
                        a.IsUserInitiated(&mut user)?;
                        a.IsRedirected(&mut redirect)?;
                        if user.as_bool()
                            && !redirect.as_bool()
                            && protocol::external(&uri)
                        {
                            events_nav.push(Event::External(uri));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let changed = events.clone();
            let counter = serial.clone();
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, _| {
                    counter.set(next_document());
                    changed.push(Event::Navigating);
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_FrameNavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                    let a = a.ok_or(E_POINTER)?;
                    let uri = string(|p| a.Uri(p))?;
                    a.SetCancel(uri != "about:blank" && !protocol::application(&uri))
                })),
                &mut token,
            )?;
            let opens = events.clone();
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |sender, a| {
                    let a = a.ok_or(E_POINTER)?;
                    a.SetHandled(true)?;
                    let mut user = BOOL::default();
                    a.IsUserInitiated(&mut user)?;
                    if user.as_bool() {
                        let uri = string(|p| a.Uri(p))?;
                        if protocol::application(&uri) {
                            sender.ok_or(E_POINTER)?.Navigate(&wide(&uri))?;
                        } else if protocol::external(&uri) {
                            opens.push(Event::External(uri));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            if challenge.is_some() {
                core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(|_, args| {
                        args.ok_or(E_POINTER)?.SetCancel(true)
                    })),
                    &mut token,
                )?;
            }
            core.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                    let a = a.ok_or(E_POINTER)?;
                    if !protocol::application(&string(|p| a.Uri(p))?) {
                        a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let messages = events.clone();
            let counter = serial.clone();
            let target = verification.clone();
            core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |v, a| {
                    let a = a.ok_or(E_POINTER)?;
                    let v = v.ok_or(E_POINTER)?;
                    let source = string(|p| a.Source(p))?;
                    let current = string(|p| v.Source(p))?;
                    if !protocol::dashboard(&source) || !protocol::dashboard(&current) {
                        return Ok(());
                    }
                    let json = string(|p| a.WebMessageAsJson(p))?;
                    if json.len() > 4096 {
                        return Ok(());
                    }
                    if let (Some(path), Some(id)) = (&target, challenge) {
                        if &current != path || &source != path {
                            return Ok(());
                        }
                        use homelab_browser::wire::desktop::VerificationInput;
                        match serde_json::from_str(&json) {
                            Ok(VerificationInput::Closed(s))
                                if s == format!("browser-verification-closed:{id}") =>
                            {
                                messages.push(Event::Verified(counter.get()))
                            }
                            Ok(VerificationInput::Bounds((x, y, w, h))) => {
                                messages.push(Event::Clip(
                                    counter.get(),
                                    [x.0 as i32, y.0 as i32, w.0 as i32, h.0 as i32],
                                ))
                            }
                            _ => {}
                        }
                    } else if let Some(req) = protocol::request(&source, &current, &json)
                    {
                        messages.push(Event::Request(counter.get(), req));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let completion = events.clone();
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, a| {
                    let a = a.ok_or(E_POINTER)?;
                    let mut success = BOOL::default();
                    a.IsSuccess(&mut success)?;
                    let mut status = 0;
                    a.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?
                        .HttpStatusCode(&mut status)?;
                    let mut error = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                    a.WebErrorStatus(&mut error)?;
                    if success.as_bool() && status < 500 {
                        completion.push(Event::PageReady(attempt));
                    } else if error != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                        completion.push(Event::Unavailable(attempt, false));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    events.push(Event::Unavailable(attempt, true));
                    Ok(())
                })),
                &mut token,
            )?;
            core.Navigate(&wide(&url))?;
        }
        Ok(Self {
            view,
            host,
            serial,
            verification,
        })
    }
    pub fn resize(&self, bounds: RECT) -> Result<(), Box<dyn Error>> {
        let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        unsafe {
            if SetWindowPos(
                self.host.hwnd,
                HWND_BOTTOM,
                bounds.left,
                bounds.top,
                width,
                height,
                SWP_NOACTIVATE,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            self.view.set_bounds(RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            })?;
            self.view.controller.NotifyParentWindowPositionChanged()?;
        }
        Ok(())
    }
    pub fn display(&self, visible: bool, interactive: bool) {
        unsafe {
            EnableWindow(self.host.hwnd, i32::from(interactive));
            let _ = self.view.controller.SetIsVisible(visible);
            SetWindowPos(
                self.host.hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    },
            );
        }
    }
    pub fn current(&self, serial: u64) -> bool {
        self.serial.get() == serial
            && view::string(|p| unsafe { self.view.core.Source(p) }).is_ok_and(|url| {
                protocol::dashboard(&url)
                    && self.verification.as_ref().is_none_or(|v| v == &url)
            })
    }
    pub fn cancel(&self, id: Uuid) {
        if self.current(self.serial.get()) && self.verification.is_some() {
            let _ = unsafe {
                self.view.core.PostWebMessageAsString(&wide(
                    &homelab_browser::wire::desktop::CancelVerification::for_id(id).0,
                ))
            };
        }
    }
    pub fn post(&self, json: serde_json::Value) {
        if self.verification.is_none() && self.current(self.serial.get()) {
            let _ = unsafe {
                self.view
                    .core
                    .PostWebMessageAsJson(&wide(&json.to_string()))
            };
        }
    }
}
