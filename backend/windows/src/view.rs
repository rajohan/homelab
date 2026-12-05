//! WebView2 initialization and the immutable, offline UI served inside native dialogs.
use std::{error::Error, path::Path, result::Result, sync::mpsc};

use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use webview2_windows::{
    Win32::{Foundation::E_POINTER, UI::Shell::SHCreateMemStream},
    core::{HSTRING, Interface, PCWSTR, PWSTR, Result as ComResult},
};
use windows::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::LibraryLoader::{
    FindResourceW, GetModuleHandleW, LoadResource, LockResource, SizeofResource,
};

pub fn wide(value: &str) -> HSTRING {
    HSTRING::from(value)
}

pub fn string(get: impl FnOnce(*mut PWSTR) -> ComResult<()>) -> ComResult<String> {
    let mut value = PWSTR::null();
    let result = get(&mut value);
    let text = take_pwstr(value);
    result.map(|()| text)
}

pub struct Surface {
    pub environment: ICoreWebView2Environment,
    pub controller: ICoreWebView2Controller,
    pub core: ICoreWebView2,
}

impl Surface {
    pub fn set_bounds(&self, rect: RECT) -> ComResult<()> {
        let RECT {
            left,
            top,
            right,
            bottom,
        } = rect;
        unsafe {
            self.controller
                .SetBounds(webview2_windows::Win32::Foundation::RECT {
                    left,
                    top,
                    right,
                    bottom,
                })
        }
    }

    pub fn environment(
        runtime: Option<&Path>,
        profile: &Path,
        options: Option<&ICoreWebView2EnvironmentOptions>,
    ) -> Result<ICoreWebView2Environment, Box<dyn Error>> {
        crate::installation::local_path(profile, true)?;
        if profile.is_file() {
            return Err("WebView2 profile must be a directory".into());
        }
        if let Some(path) = runtime {
            crate::installation::local_path(path, false)?;
        }
        let runtime = runtime.map(|p| HSTRING::from(p.as_os_str()));
        let profile = HSTRING::from(profile.as_os_str());
        let options = options.cloned();
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                crate::loader::create_environment(
                    runtime
                        .as_ref()
                        .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
                    &profile,
                    options.as_ref(),
                    &handler,
                )
                .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |status, environment| {
                let _ = tx.send(
                    status.and_then(|()| environment.ok_or_else(|| E_POINTER.into())),
                );
                Ok(())
            }),
        )?;
        Ok(rx.recv()??)
    }

    pub fn new(
        parent: HWND,
        environment: &ICoreWebView2Environment,
        private_profile: Option<&str>,
    ) -> Result<Self, Box<dyn Error>> {
        let (tx, rx) = mpsc::channel();
        let env = environment.clone();
        let parent = webview2_windows::Win32::Foundation::HWND(parent.0);
        let private_profile = private_profile.map(wide);
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                let create = || -> ComResult<()> {
                    if let Some(name) = &private_profile {
                        let env: ICoreWebView2Environment10 = env.cast()?;
                        let options = env.CreateCoreWebView2ControllerOptions()?;
                        options.SetProfileName(name)?;
                        options.SetIsInPrivateModeEnabled(true)?;
                        env.CreateCoreWebView2ControllerWithOptions(
                            parent, &options, &handler,
                        )
                    } else {
                        env.CreateCoreWebView2Controller(parent, &handler)
                    }
                };
                create().map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |status, controller| {
                let _ = tx.send(
                    status.and_then(|()| controller.ok_or_else(|| E_POINTER.into())),
                );
                Ok(())
            }),
        )?;
        let controller = rx.recv()??;
        let core = unsafe { controller.CoreWebView2()? };
        Ok(Self {
            environment: environment.clone(),
            controller,
            core,
        })
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

/// Resource data belongs to this executable and remains valid until process exit.
fn resource(id: u16) -> Option<&'static [u8]> {
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        if module.is_null() {
            return None;
        }
        let handle =
            FindResourceW(module, usize::from(id) as *const u16, 10 as *const u16);
        if handle.is_null() {
            return None;
        }
        let length = SizeofResource(module, handle);
        let loaded = LoadResource(module, handle);
        if loaded.is_null() || length == 0 {
            return None;
        }
        let ptr = LockResource(loaded).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(ptr, length as usize))
    }
}

pub fn packaged(
    surface: &Surface,
    origin: &'static str,
    stylesheet: &'static str,
) -> ComResult<()> {
    let core = &surface.core;
    let env = surface.environment.clone();
    let page = format!("{origin}/index.html");
    let routes = [
        (page.clone(), 101, "text/html"),
        (format!("{origin}/main.js"), 102, "text/javascript"),
        (format!("{origin}/{stylesheet}"), 103, "text/css"),
    ];
    let mut token = 0;
    unsafe {
        let settings = core.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        core.AddWebResourceRequestedFilter(
            &wide("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_,args| {
            let args = args.ok_or(E_POINTER)?;
            let request = args.Request()?;
            let uri = string(|p| request.Uri(p))?;
            let get = string(|p| request.Method(p))? == "GET";
            let asset = routes.iter().find(|(url,_,_)| get && *url == uri)
                .and_then(|(_,id,mime)| resource(*id).map(|data| (data,*mime)));
            let (stream, status, reason, mime) = match asset {
                Some((data,mime)) => (Some(SHCreateMemStream(Some(data)).ok_or(E_POINTER)?), 200,"OK",mime),
                None => (None,403,"Forbidden","text/plain"),
            };
            let headers = format!("Content-Type: {mime}; charset=utf-8\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
            let response = env.CreateWebResourceResponse(stream.as_ref(), status, &wide(reason), &wide(&headers))?;
            args.SetResponse(&response)
        })), &mut token)?;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let args = args.ok_or(E_POINTER)?;
                args.SetCancel(string(|p| args.Uri(p)).as_deref() != Ok(page.as_str()))
            })),
            &mut token,
        )?;
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                args.ok_or(E_POINTER)?.SetCancel(true)
            })),
            &mut token,
        )?;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                args.ok_or(E_POINTER)?.SetHandled(true)
            })),
            &mut token,
        )?;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                args.ok_or(E_POINTER)?
                    .SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
            })),
            &mut token,
        )?;
    }
    Ok(())
}
