//! Present a full-resolution WebView in a smaller Windows pane without resizing
//! the renderer when a stream reads a frame. Only site content uses composition.
use super::page::Result;
use crate::view::Surface;
use std::{cell::RefCell, rc::Rc, sync::mpsc};
use webview2_com::{
    CreateCoreWebView2CompositionControllerCompletedHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use webview2_windows::{
    Win32::Foundation::{E_POINTER, HWND as WebHwnd, POINT as WebPoint},
    core::Interface,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Direct3D11::*,
        DirectComposition::*,
        Dxgi::{Common::*, IDXGIDevice, IDXGISurface},
        Gdi::ScreenToClient,
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;

pub struct Stage {
    hwnd: HWND,
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    render: ID3D11Device,
    invalid: std::cell::Cell<bool>,
    context: ID3D11DeviceContext,
}
struct Active {
    hwnd: HWND,
    controller: ICoreWebView2CompositionController,
    visual: IDCompositionVisual2,
    bounds: RECT,
    // Native resizes follow the window continuously and need no snapshot.
    size: Option<RECT>,
    scale: f64,
}
// The isolated browser runs a single site canvas on its STA. Clone before
// calling WebView2 because focus and capture can dispatch another message.
thread_local! {
    static ACTIVE: RefCell<Option<Rc<Active>>> = const { RefCell::new(None) };
}
impl Stage {
    pub fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let (render, context) = crate::capture::device()?;
            let dxgi: IDXGIDevice = windows::core::Interface::cast(&render)?;
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(&dxgi)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let root = device.CreateVisual()?;
            target.SetRoot(&root)?;
            device.Commit()?;
            Ok(Self {
                hwnd,
                device,
                _target: target,
                root,
                render,
                invalid: Default::default(),
                context,
            })
        }
    }
    pub fn lost(&self) -> bool {
        let active = ACTIVE.with_borrow(Clone::clone);
        // A live WebView2 process does not imply that it still has a target.
        // Check the attachment itself, not the colour of the page.
        unsafe {
            self.invalid.get()
                || self.render.GetDeviceRemovedReason().is_err()
                || active.is_some_and(|a| a.controller.RootVisualTarget().is_err())
        }
    }
    pub fn create(&self, environment: &ICoreWebView2Environment) -> Result<Surface> {
        let parent = WebHwnd(self.hwnd.0);
        let env: ICoreWebView2Environment3 = environment.cast()?;
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2CompositionControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                env.CreateCoreWebView2CompositionController(parent, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |status, controller| {
                let _ = tx.send(
                    status.and_then(|()| controller.ok_or_else(|| E_POINTER.into())),
                );
                Ok(())
            }),
        )?;
        let controller: ICoreWebView2Controller = rx.recv()??.cast()?;
        let core = unsafe { controller.CoreWebView2()? };
        Ok(Surface {
            environment: environment.clone(),
            controller,
            core,
        })
    }
    pub fn present(
        &self,
        surface: &Surface,
        bounds: RECT,
        size: Option<RECT>,
        scale: f64,
    ) -> Result<()> {
        let controller: ICoreWebView2CompositionController = surface.controller.cast()?;
        let previous = ACTIVE.with_borrow(Clone::clone);
        unsafe {
            let visual =
                if let Some(active) = previous.filter(|v| v.controller == controller) {
                    active.visual.clone()
                } else {
                    let root = self.device.CreateVisual()?;
                    // webview2-com uses a different windows crate. Transfer one
                    // owned COM reference through their common IUnknown ABI.
                    let visual = webview2_windows::core::IUnknown::from_raw(
                        windows::core::Interface::into_raw(root.clone()),
                    );
                    controller.SetRootVisualTarget(&visual)?;
                    self.root.RemoveAllVisuals()?;
                    self.root.AddVisual(&root, false, None)?;
                    root
                };
            let transform = self.device.CreateScaleTransform()?;
            transform.SetScaleX2(scale as f32)?;
            transform.SetScaleY2(scale as f32)?;
            visual.SetTransform(&transform)?;
            visual.SetOffsetX2(bounds.left as f32)?;
            visual.SetOffsetY2(bounds.top as f32)?;
            self.device.Commit()?;
            ACTIVE.replace(Some(Rc::new(Active {
                hwnd: self.hwnd,
                controller,
                visual,
                bounds,
                size,
                scale,
            })));
        }
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        ACTIVE.take();
    }
}

pub fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_MOUSEMOVE..=WM_MOUSEHWHEEL | WM_MOUSELEAVE | WM_SETCURSOR | WM_GETOBJECT
    ) {
        return None;
    }
    let active = ACTIVE
        .with_borrow(Clone::clone)
        .filter(|a| a.hwnd == hwnd)?;
    let controller = &active.controller;
    unsafe {
        if msg == WM_GETOBJECT {
            use webview2_windows::Win32::{
                Foundation as Win,
                UI::Accessibility::{
                    IRawElementProviderSimple, UiaReturnRawElementProvider,
                    UiaRootObjectId,
                },
            };
            if l.0 as i32 != UiaRootObjectId {
                return None;
            }
            let provider: IRawElementProviderSimple = controller
                .cast::<ICoreWebView2CompositionController2>()
                .ok()?
                .AutomationProvider()
                .ok()?
                .cast()
                .ok()?;
            return Some(LRESULT(
                UiaReturnRawElementProvider(
                    WebHwnd(hwnd.0),
                    Win::WPARAM(w.0),
                    Win::LPARAM(l.0),
                    &provider,
                )
                .0,
            ));
        }
        if !IsWindowEnabled(hwnd).as_bool() {
            return None;
        }
        if msg == WM_SETCURSOR {
            let mut cursor = Default::default();
            controller.Cursor(&mut cursor).ok()?;
            SetCursor(Some(HCURSOR(cursor.0)));
            return Some(LRESULT(1));
        }
        let mut point = POINT {
            x: l.0 as i16 as i32,
            y: (l.0 >> 16) as i16 as i32,
        };
        if matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
            && !ScreenToClient(hwnd, &mut point).as_bool()
        {
            return None;
        }
        let b = active.bounds;
        let inside =
            (b.left..b.right).contains(&point.x) && (b.top..b.bottom).contains(&point.y);
        if !inside && msg != WM_MOUSELEAVE && GetCapture() != hwnd {
            if msg == WM_MOUSEMOVE {
                let _ = controller.SendMouseInput(
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                    0,
                    WebPoint::default(),
                );
                SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            }
            return None;
        }
        if msg == WM_MOUSEMOVE {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                ..Default::default()
            };
            let _ = TrackMouseEvent(&mut tracking);
        }
        if matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONDBLCLK
                | WM_MBUTTONDBLCLK
                | WM_XBUTTONDBLCLK
        ) {
            controller
                .cast::<ICoreWebView2Controller>()
                .ok()?
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                .ok()?;
            SetCapture(hwnd);
        }
        let data = match msg {
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => (w.0 >> 16) as i16 as u32,
            WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK => (w.0 >> 16) as u16 as u32,
            _ => 0,
        };
        let pos = if msg == WM_MOUSELEAVE {
            WebPoint::default()
        } else {
            WebPoint {
                x: (f64::from(point.x - b.left) / active.scale).floor() as i32,
                y: (f64::from(point.y - b.top) / active.scale).floor() as i32,
            }
        };
        let sent = controller.SendMouseInput(
            COREWEBVIEW2_MOUSE_EVENT_KIND(msg as i32),
            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(w.0 as u16 as i32),
            data,
            pos,
        );
        if matches!(
            msg,
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP
        ) && GetCapture() == hwnd
            && w.0 & 0x73 == 0
        {
            let _ = ReleaseCapture();
        }
        sent.ok()?;
        Some(LRESULT(0))
    }
}

// WebView2 and our scale transform commit independently. Keep the previous
// renderer frame on the same composition target during a resolution change.
pub struct Transition<'a> {
    stage: &'a Stage,
    cover: IDCompositionVisual2,
}
impl Drop for Transition<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.stage.root.RemoveVisual(&self.cover).is_err()
                || self.stage.device.Commit().is_err()
            {
                self.stage.invalid.set(true);
            }
        }
    }
}
impl Stage {
    pub fn transition(
        &self,
        page: &super::page::Page,
        size: Option<RECT>,
    ) -> Result<Option<Transition<'_>>> {
        let controller: ICoreWebView2CompositionController =
            page.view.controller.cast()?;
        let Some(active) = ACTIVE
            .with_borrow(Clone::clone)
            .filter(|a| a.controller == controller)
        else {
            return Ok(None);
        };
        if active.size == size || unsafe { !IsWindowVisible(self.hwnd).as_bool() } {
            return Ok(None);
        }
        let b = active.bounds;
        let (w, h) = ((b.right - b.left) as u32, (b.bottom - b.top) as u32);
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 8_388_608 {
            return Ok(None);
        }
        let Some(pic) = super::preview::Reader::default()
            .collect(page, std::time::Duration::from_millis(60))?
        else {
            return Ok(None);
        };
        let mut pixels = vec![0; w as usize * h as usize * 4];
        pic.bgra(w, h, &mut pixels)?;
        unsafe {
            let image = self.device.CreateSurface(
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_IGNORE,
            )?;
            let mut origin = POINT::default();
            let update: IDXGISurface = image.BeginDraw(None, &mut origin)?;
            let resource: ID3D11Texture2D = match windows::core::Interface::cast(&update)
            {
                Ok(buffer) => buffer,
                Err(error) => {
                    let _ = image.EndDraw();
                    return Err(error.into());
                }
            };
            let region = D3D11_BOX {
                left: origin.x as u32,
                top: origin.y as u32,
                front: 0,
                right: origin.x as u32 + w,
                bottom: origin.y as u32 + h,
                back: 1,
            };
            self.context.UpdateSubresource(
                &resource,
                0,
                Some(&region),
                pixels.as_ptr().cast(),
                w * 4,
                0,
            );
            image.EndDraw()?;
            let still = self.device.CreateVisual()?;
            still.SetContent(&image)?;
            still.SetOffsetX2(b.left as f32)?;
            still.SetOffsetY2(b.top as f32)?;
            // Keep the renderer attached while its size changes. Replacing the
            // entire target with the snapshot disconnects the only live surface.
            self.root.AddVisual(&still, true, &active.visual)?;
            let guard = Transition {
                stage: self,
                cover: still,
            };
            self.device.Commit()?;
            self.device.WaitForCommitCompletion()?;
            // Wait until DWM has presented the cover before WebView2 swaps buffers.
            windows::Win32::Graphics::Dwm::DwmFlush()?;
            Ok(Some(guard))
        }
    }
}
