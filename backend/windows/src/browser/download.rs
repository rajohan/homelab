use super::{
    page::{Page, Result, devtools},
    runtime,
};
use crate::view::{string, wide};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use uuid::Uuid;
use webview2_com::{DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*};
use webview2_windows::{
    Win32::{
        Foundation::E_POINTER,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::*,
    },
    core::Interface,
};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow},
};

pub struct Request {
    event: ICoreWebView2DownloadStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    tab: Uuid,
    doc: Uuid,
    epoch: Uuid,
    parent: HWND,
    generation: u64,
}
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            let _ = self.deferral.Complete();
        }
    }
}
#[derive(Clone)]
pub struct Downloads {
    pending: Rc<RefCell<Option<Request>>>,
    presentation: Rc<Cell<Option<(Uuid, Uuid)>>>,
    changes: Arc<AtomicU64>,
    pages: HWND,
    choosing: Rc<Cell<bool>>,
}
impl Downloads {
    pub fn new(pages: HWND, changes: Arc<AtomicU64>) -> Self {
        Self {
            pending: Default::default(),
            presentation: Default::default(),
            changes,
            pages,
            choosing: Default::default(),
        }
    }
    pub fn present(&self, tab: Uuid, epoch: Option<Uuid>) {
        self.presentation.set(epoch.map(|e| (tab, e)));
    }
    pub fn listen(&self, page: &Page) -> Result<()> {
        let state = self.clone();
        let doc = page.document.clone();
        let tab = page.id;
        let mut t = 0;
        unsafe {
            page.view
                .core
                .cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |sender, e| {
                        let e = e.ok_or(E_POINTER)?;
                        e.SetCancel(true)?;
                        e.SetHandled(true)?;
                        let Some((selected, epoch)) = state.presentation.get() else {
                            return Ok(());
                        };
                        if tab != selected
                            || state.pending.borrow().is_some()
                            || state.choosing.get()
                        {
                            return Ok(());
                        }
                        let parent = GetAncestor(state.pages, GA_ROOT);
                        if parent.0.is_null() || GetForegroundWindow() != parent {
                            return Ok(());
                        }
                        let c = sender.ok_or(E_POINTER)?;
                        if !runtime::website(&string(|p| c.Source(p))?) {
                            return Ok(());
                        }
                        let uri = string(|p| e.DownloadOperation()?.Uri(p))?;
                        if !runtime::website(uri.strip_prefix("blob:").unwrap_or(&uri)) {
                            return Ok(());
                        }
                        let deferral = e.GetDeferral()?;
                        *state.pending.borrow_mut() = Some(Request {
                            event: e,
                            deferral,
                            tab,
                            doc: doc.get(),
                            epoch,
                            parent,
                            generation: state.changes.load(Ordering::Acquire),
                        });
                        Ok(())
                    })),
                    &mut t,
                )?;
        }
        Ok(())
    }
    /// A download waits for its place on the PC.
    pub fn waiting(&self) -> bool {
        self.pending.borrow().is_some()
    }
    pub fn choose(&self, page: &Page, current: impl Fn() -> bool) -> Result<()> {
        let Some(request) = self.pending.borrow_mut().take() else {
            return Ok(());
        };
        let authorized = || {
            current()
                && page.id == request.tab
                && page.document.get() == request.doc
                && self.presentation.get() == Some((request.tab, request.epoch))
                && self.changes.load(Ordering::Acquire) == request.generation
                && unsafe { GetAncestor(self.pages, GA_ROOT) } == request.parent
        };
        if !authorized() || unsafe { GetForegroundWindow() } != request.parent {
            return Ok(());
        }
        let tree = devtools(&page.view.core, "Page.getFrameTree", json!({}))?;
        let frame = tree
            .pointer("/frameTree/frame/id")
            .and_then(serde_json::Value::as_str)
            .ok_or("No file origin")?;
        let context = devtools(
            &page.view.core,
            "Page.createIsolatedWorld",
            json!({"frameId":frame,"worldName":"homelab-browser-files"}),
        )?;
        let activation = devtools(
            &page.view.core,
            "Runtime.callFunctionOn",
            json!({"executionContextId":context["executionContextId"],"functionDeclaration":"function(){return document.hasFocus() && navigator.userActivation.isActive}","returnByValue":true}),
        )?;
        if activation
            .pointer("/result/value")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
            || !authorized()
            || unsafe { GetForegroundWindow() } != request.parent
        {
            return Ok(());
        }
        let address = string(|p| unsafe { request.event.DownloadOperation()?.Uri(p) })?;
        let origin = url::Url::parse(address.strip_prefix("blob:").unwrap_or(&address))?
            .origin()
            .ascii_serialization();
        let suggested = string(|p| unsafe { request.event.ResultFilePath(p) })?;
        let basename = std::path::Path::new(&suggested)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("download");
        unsafe {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()?
                    | FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST
                    | FOS_OVERWRITEPROMPT
                    | FOS_NOCHANGEDIR,
            )?;
            dialog.SetTitle(&wide(&format!("Save file from {origin}")))?;
            dialog.SetFileName(&wide(basename))?;
            self.choosing.set(true);
            let chosen = dialog.Show(Some(webview2_windows::Win32::Foundation::HWND(
                request.parent.0,
            )));
            self.choosing.set(false);
            if chosen.is_err() || !authorized() {
                return Ok(());
            }
            let path = webview2_com::take_pwstr(
                dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
            );
            if !std::path::Path::new(&path).is_absolute() {
                return Ok(());
            }
            request.event.SetResultFilePath(&wide(&path))?;
            request.event.SetHandled(false)?;
            request.event.SetCancel(false)?;
        }
        Ok(())
    }
}
