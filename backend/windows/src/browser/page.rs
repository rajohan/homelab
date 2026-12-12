use super::runtime;
use crate::view::{Surface, string, wide};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
};
use uuid::Uuid;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use webview2_windows::{
    Win32::{Foundation::E_POINTER, System::Com::IStream},
    core::{Interface, Result as ComResult},
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub enum WindowRequest {
    Popup {
        tab: Uuid,
        doc: Uuid,
        event: ICoreWebView2NewWindowRequestedEventArgs,
        ready: Deferred,
    },
    Close(Uuid),
}
pub struct Deferred(ICoreWebView2Deferral);
impl Drop for Deferred {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Complete();
        }
    }
}

pub struct Page {
    pub view: Surface,
    pub id: Uuid,
    pub document: Rc<Cell<Uuid>>,
    pub loaded: Rc<Cell<bool>>,
    // Compositor scale and touch mode used to map the remote frame into this page.
    pub presentation: Cell<(f64, bool)>,
    pub emulated_size: Cell<Option<(i32, i32)>>,
    /// What the page reported to its console since the model last looked.
    pub problems: Rc<RefCell<homelab_browser::diagnostics::Problems>>,
    /// How often the operator changed this tab.
    pub generation: Cell<u64>,
    /// The operator typed here after Mira last acted here.
    pub human: Cell<bool>,
    /// Mira is kept out while the operator enters a secret.
    pub shield: Cell<bool>,
    /// The size of the page in its own units when Mira last saw it.
    pub seen_size: Cell<(f64, f64)>,
    /// The count of the operator's keys and presses in the document when last read.
    pub inputs: Cell<Option<u64>>,
    /// The focus was in a frame of the page when last read.
    pub framed: Cell<bool>,
    /// The document where a secret was entered, and whether its secrets cannot be
    /// looked for.
    pub sealed: std::cell::RefCell<Option<(String, bool)>>,
    /// The view has the keyboard of the PC.
    pub focused: Rc<Cell<bool>>,
}
/// Counts the keys and presses a document receives, out of the page's reach.
pub const INPUTS: &str = "(()=>{let n=0;for(const k of ['keydown','pointerdown','wheel'])addEventListener(k,e=>{if(e.isTrusted)n++},{capture:true,passive:true});Object.defineProperty(globalThis,'miraInputs',{get:()=>n})})()";
/// Reads that count, and whether the focus sits in a frame of the page.
const READ_INPUTS: &str = "[globalThis.miraInputs|0,['IFRAME','FRAME'].includes(document.activeElement?.tagName)]";
impl Page {
    /// The keys and presses this tab's documents have received, and whether a frame has
    /// the focus. Every frame the page can be asked about keeps its own count; a frame
    /// of another site runs elsewhere and is covered by the focus alone.
    pub fn received(&self) -> Option<(u64, bool)> {
        let core = &self.view.core;
        let tree = devtools(core, "Page.getFrameTree", serde_json::json!({})).ok()?;
        let read = |frame: &serde_json::Value| {
            let world = devtools(
                core,
                "Page.createIsolatedWorld",
                serde_json::json!({"frameId":frame["id"],"worldName":"mira-input"}),
            )
            .ok()?;
            let read = devtools(
                core,
                "Runtime.evaluate",
                serde_json::json!({"expression":READ_INPUTS,"returnByValue":true,"contextId":world["executionContextId"]}),
            )
            .ok()?;
            let value = &read["result"]["value"];
            Some((value[0].as_u64()?, value[1].as_bool()?))
        };
        let (mut count, framed) = read(&tree["frameTree"]["frame"])?;
        let mut pending = vec![&tree["frameTree"]];
        let mut frames = 0;
        while let Some(node) = pending.pop() {
            for child in node["childFrames"].as_array().into_iter().flatten() {
                frames += 1;
                if frames > 32 {
                    break;
                }
                // A frame that is on its way out answers nothing: it adds nothing.
                count += read(&child["frame"]).map_or(0, |(count, _)| count);
                pending.push(child);
            }
        }
        Some((count, framed))
    }
    /// The operator changed this tab: what Mira saw of it no longer holds.
    pub fn touch(&self) {
        self.generation.set(self.generation.get() + 1);
        self.human.set(true);
    }
    pub fn new(
        view: Surface,
        failed: Rc<Cell<bool>>,
        graphics_reset: Rc<Cell<bool>>,
        popup: mpsc::Sender<WindowRequest>,
    ) -> Result<Self> {
        unsafe {
            view.controller
                .cast::<ICoreWebView2Controller2>()?
                // A page that sets no background of its own is white, as in any browser.
                .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                })?;
        }
        let core = &view.core;
        let id = Uuid::new_v4();
        let doc = Rc::new(Cell::new(Uuid::new_v4()));
        let loaded = Rc::new(Cell::new(true));
        let navigation = Rc::new(Cell::new(0u64));
        let focused = Rc::new(Cell::new(false));
        let mut t = 0;
        unsafe {
            for (held, gained) in [(focused.clone(), true), (focused.clone(), false)] {
                let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
                    held.set(gained);
                    Ok(())
                }));
                if gained {
                    view.controller.add_GotFocus(&handler, &mut t)?;
                } else {
                    view.controller.add_LostFocus(&handler, &mut t)?;
                }
            }
            let s = core.Settings()?;
            s.SetIsWebMessageEnabled(false)?;
            s.SetAreHostObjectsAllowed(false)?;
            s.SetAreDevToolsEnabled(false)?;
            s.SetAreDefaultContextMenusEnabled(false)?;
            s.SetIsBuiltInErrorPageEnabled(false)?;
            s.SetAreDefaultScriptDialogsEnabled(false)?;
            s.SetIsZoomControlEnabled(false)?;
            s.cast::<ICoreWebView2Settings3>()?
                .SetAreBrowserAcceleratorKeysEnabled(false)?;
            let s = s.cast::<ICoreWebView2Settings4>()?;
            s.SetIsGeneralAutofillEnabled(false)?;
            s.SetIsPasswordAutosaveEnabled(false)?;
            view.controller
                .cast::<ICoreWebView2Controller4>()?
                .SetAllowExternalDrop(false)?;
            let (generation, loading, nav) =
                (doc.clone(), loaded.clone(), navigation.clone());
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, e| {
                    let e = e.ok_or(E_POINTER)?;
                    let uri = string(|p| e.Uri(p))?;
                    if uri != "about:blank" && !runtime::website(&uri) {
                        return e.SetCancel(true);
                    }
                    let mut n = 0;
                    e.NavigationId(&mut n)?;
                    generation.set(Uuid::new_v4());
                    loading.set(false);
                    nav.set(n);
                    Ok(())
                })),
                &mut t,
            )?;
            let (generation, loading) = (doc.clone(), loaded.clone());
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, e| {
                    generation.set(Uuid::new_v4());
                    let mut new_document = Default::default();
                    e.ok_or(E_POINTER)?.IsNewDocument(&mut new_document)?;
                    if !new_document.as_bool() {
                        loading.set(true);
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            let (loading, nav) = (loaded.clone(), navigation.clone());
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, e| {
                    let mut n = 0;
                    e.ok_or(E_POINTER)?.NavigationId(&mut n)?;
                    if nav.get() == n {
                        loading.set(true);
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            let (loading, nav) = (loaded.clone(), navigation);
            core.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, e| {
                    let mut n = 0;
                    e.ok_or(E_POINTER)?.NavigationId(&mut n)?;
                    if nav.get() == n {
                        loading.set(true);
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            core.add_FrameNavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, e| {
                    let e = e.ok_or(E_POINTER)?;
                    let uri = string(|p| e.Uri(p))?;
                    if !matches!(uri.as_str(), "about:blank" | "about:srcdoc")
                        && !runtime::website(&uri)
                    {
                        e.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            let env = view.environment.clone();
            core.cast::<ICoreWebView2_22>()?
                .AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &wide("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?;
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, e| {
                    let e = e.ok_or(E_POINTER)?;
                    let uri = string(|p| e.Request()?.Uri(p))?;
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    e.ResourceContext(&mut kind)?;
                    if !runtime::resource(&uri) {
                        let reply = env.CreateWebResourceResponse(
                            None::<&IStream>,
                            403,
                            &wide("Forbidden"),
                            &wide(""),
                        )?;
                        e.SetResponse(&reply)?;
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            let close = popup.clone();
            core.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    let _ = close.send(WindowRequest::Close(id));
                    Ok(())
                })),
                &mut t,
            )?;
            let generation = doc.clone();
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, e| {
                    let e = e.ok_or(E_POINTER)?;
                    e.SetHandled(true)?;
                    let mut initiated = Default::default();
                    e.IsUserInitiated(&mut initiated)?;
                    let uri = string(|p| e.Uri(p))?;
                    if initiated.as_bool() && runtime::website(&uri) {
                        let ready = Deferred(e.GetDeferral()?);
                        let _ = popup.send(WindowRequest::Popup {
                            tab: id,
                            doc: generation.get(),
                            event: e,
                            ready,
                        });
                    }
                    Ok(())
                })),
                &mut t,
            )?;
            core.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, e| {
                    e.ok_or(E_POINTER)?
                        .SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
                })),
                &mut t,
            )?;
            core.cast::<ICoreWebView2_10>()?
                .add_BasicAuthenticationRequested(
                    &BasicAuthenticationRequestedEventHandler::create(Box::new(
                        |_, e| e.ok_or(E_POINTER)?.SetCancel(true),
                    )),
                    &mut t,
                )?;
            core.cast::<ICoreWebView2_5>()?
                .add_ClientCertificateRequested(
                    &ClientCertificateRequestedEventHandler::create(Box::new(|_, e| {
                        let e = e.ok_or(E_POINTER)?;
                        e.SetCancel(true)?;
                        e.SetHandled(true)
                    })),
                    &mut t,
                )?;
            core.cast::<ICoreWebView2_14>()?
                .add_ServerCertificateErrorDetected(
                    &ServerCertificateErrorDetectedEventHandler::create(Box::new(
                        |_, e| {
                            e.ok_or(E_POINTER)?.SetAction(
                                COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL,
                            )
                        },
                    )),
                    &mut t,
                )?;
            core.cast::<ICoreWebView2_18>()?
                .add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, e| {
                        e.ok_or(E_POINTER)?.SetCancel(true)
                    })),
                    &mut t,
                )?;
            core.cast::<ICoreWebView2_25>()?.add_SaveAsUIShowing(
                &SaveAsUIShowingEventHandler::create(Box::new(|_, e| {
                    e.ok_or(E_POINTER)?.SetCancel(true)
                })),
                &mut t,
            )?;
            core.cast::<ICoreWebView2_27>()?.add_ScreenCaptureStarting(
                &ScreenCaptureStartingEventHandler::create(Box::new(|_, e| {
                    e.ok_or(E_POINTER)?.SetCancel(true)
                })),
                &mut t,
            )?;
            core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    // WebView2 restarts its GPU process. Reattach after returning
                    // from the callback, keeping the existing pages and grants.
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    if let Some(args) = args
                        && args.ProcessFailedKind(&mut kind).is_ok()
                        && kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED
                    {
                        graphics_reset.set(true);
                    } else {
                        failed.set(true);
                    }
                    Ok(())
                })),
                &mut t,
            )?;
        }
        Ok(Self {
            view,
            id,
            document: doc,
            loaded,
            presentation: Cell::new((1., false)),
            emulated_size: Cell::new(None),
            problems: Rc::default(),
            generation: Cell::new(0),
            human: Cell::new(false),
            shield: Cell::new(false),
            seen_size: Cell::new((1., 1.)),
            inputs: Cell::new(None),
            framed: Cell::new(false),
            sealed: std::cell::RefCell::new(None),
            focused,
        })
    }
    // A preview includes scrollbars. CSS visualViewport.clientWidth excludes
    // them, so use the full renderer bounds when mapping desktop coordinates.
    pub fn frame_ratios(&self, frame: (u32, u32)) -> Result<(f64, f64)> {
        if frame.0 == 0 || frame.1 == 0 {
            return Err("No displayed frame".into());
        }
        let (w, h) = if self.presentation.get().1 {
            let metrics = devtools(
                &self.view.core,
                "Page.getLayoutMetrics",
                serde_json::json!({}),
            )?;
            let css = &metrics["cssVisualViewport"];
            (
                css["clientWidth"].as_f64().ok_or("No viewport")?,
                css["clientHeight"].as_f64().ok_or("No viewport")?,
            )
        } else {
            let c = &self.view.controller;
            let mut zoom = 1.;
            unsafe {
                c.ZoomFactor(&mut zoom)?;
            }
            let (width, height) = if let Some((w, h)) = self.emulated_size.get() {
                (f64::from(w), f64::from(h))
            } else {
                let mut r = Default::default();
                let mut dpi = 1.;
                unsafe {
                    c.Bounds(&mut r)?;
                    c.cast::<ICoreWebView2Controller3>()?
                        .RasterizationScale(&mut dpi)?;
                }
                (
                    f64::from(r.right - r.left) / dpi,
                    f64::from(r.bottom - r.top) / dpi,
                )
            };
            (width / zoom, height / zoom)
        };
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            return Err("Invalid viewport".into());
        }
        Ok((w / f64::from(frame.0), h / f64::from(frame.1)))
    }
    pub fn go_to(&self, url: &url::Url) -> ComResult<()> {
        self.navigate(url)
    }
    fn navigate(&self, url: &url::Url) -> ComResult<()> {
        self.document.set(Uuid::new_v4());
        let was_loaded = self.loaded.replace(false);
        let started = unsafe { self.view.core.Navigate(&wide(url.as_str())) };
        if started.is_err() {
            self.loaded.set(was_loaded);
        }
        started
    }
    pub fn source(&self) -> ComResult<String> {
        string(|p| unsafe { self.view.core.Source(p) })
    }
}
/// The same call for a frame of another site that this page attached to.
pub fn devtools_in(
    core: &ICoreWebView2,
    session: &str,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value> {
    let (tx, rx) = mpsc::channel();
    let c: ICoreWebView2_11 = core.cast()?;
    let s = wide(session);
    let m = wide(method);
    let arg = wide(&args.to_string());
    CallDevToolsProtocolMethodCompletedHandler::wait_for_async_operation(
        Box::new(move |h| unsafe {
            c.CallDevToolsProtocolMethodForSession(&s, &m, &arg, &h)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, data| {
            let _ = tx.send(status.map(|()| data));
            Ok(())
        }),
    )?;
    Ok(serde_json::from_str(&rx.recv()??)?)
}
pub fn devtools(
    core: &ICoreWebView2,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value> {
    let (tx, rx) = mpsc::channel();
    let c = core.clone();
    let m = wide(method);
    let arg = wide(&args.to_string());
    CallDevToolsProtocolMethodCompletedHandler::wait_for_async_operation(
        Box::new(move |h| unsafe {
            c.CallDevToolsProtocolMethod(&m, &arg, &h)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, data| {
            let _ = tx.send(status.map(|()| data));
            Ok(())
        }),
    )?;
    Ok(serde_json::from_str(&rx.recv()??)?)
}
