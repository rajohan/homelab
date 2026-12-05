use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, sync::OnceLock};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ICoreWebView2EnvironmentOptions,
};
use webview2_windows::Win32::Foundation::E_ACCESSDENIED;
use webview2_windows::core::{Error, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};
type Create =
    unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
type Version = unsafe extern "system" fn(PCWSTR, *mut PWSTR) -> HRESULT;
struct Loader {
    create: Create,
    version: Version,
}
static LOADER: OnceLock<std::result::Result<Loader, HRESULT>> = OnceLock::new();

/// Locate the pinned engine in the extracted archive or the versioned Inno installation.
pub(crate) fn browser_engine(
    directory: &Path,
) -> std::result::Result<(std::path::PathBuf, String), &'static str> {
    const UNAVAILABLE: &str = "The signed Homelab browser runtime is unavailable.";
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../package.json"))
            .map_err(|_| UNAVAILABLE)?;
    let pin = manifest
        .pointer("/config/windows/browserRuntime/version")
        .and_then(serde_json::Value::as_str)
        .ok_or(UNAVAILABLE)?;
    let staged = directory.join("browser-runtime");
    let engine = match std::fs::symlink_metadata(&staged) {
        Ok(_) => staged,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let versions = directory
                .parent()
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("versions"))
                })
                .ok_or(UNAVAILABLE)?;
            versions
                .parent()
                .ok_or(UNAVAILABLE)?
                .join("browser-engines")
                .join(pin)
        }
        Err(_) => return Err(UNAVAILABLE),
    };
    let exe = engine.join("msedgewebview2.exe");
    crate::installation::local_path(&exe, false)?;
    if !exe.is_file() {
        return Err(UNAVAILABLE);
    }
    Ok((engine, pin.to_owned()))
}
fn loader() -> Result<&'static Loader> {
    LOADER
        .get_or_init(|| {
            let path = crate::installation::package_file("WebView2Loader.dll")
                .map_err(|_| E_ACCESSDENIED)?;
            let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            unsafe {
                // COM stores callbacks beyond this call. The verified sibling stays loaded for process lifetime.
                let module = LoadLibraryExW(
                    path.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                if module.is_null() {
                    return Err(Error::from_thread().code());
                }
                let create = GetProcAddress(
                    module,
                    c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
                )
                .ok_or_else(|| Error::from_thread().code())?;
                let version = GetProcAddress(
                    module,
                    c"GetAvailableCoreWebView2BrowserVersionString"
                        .as_ptr()
                        .cast(),
                )
                .ok_or_else(|| Error::from_thread().code())?;
                Ok(Loader {
                    create: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        Create,
                    >(create),
                    version: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        Version,
                    >(version),
                })
            }
        })
        .as_ref()
        .map_err(|code| Error::from_hresult(*code))
}
/// # Safety
/// The two paths must remain valid UTF-16 strings for the duration of the call.
pub unsafe fn create_environment(
    runtime: PCWSTR,
    profile: &HSTRING,
    options: Option<&ICoreWebView2EnvironmentOptions>,
    handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
) -> Result<()> {
    unsafe {
        (loader()?.create)(
            runtime,
            PCWSTR(profile.as_ptr()),
            options.map_or(std::ptr::null_mut(), Interface::as_raw),
            handler.as_raw(),
        )
        .ok()
    }
}
pub fn available_version(
    engine: &Path,
) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let engine = HSTRING::from(engine.as_os_str());
    let loader = loader()?;
    Ok(crate::view::string(|p| unsafe {
        (loader.version)(PCWSTR(engine.as_ptr()), p).ok()
    })?)
}
