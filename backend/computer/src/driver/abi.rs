//! CUA Driver's versioned public C ABI, declared upstream in rust/include/cua_driver_abi.h.
use super::Result;
use serde_json::Value;
use std::{
    ffi::c_void,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};

type Handle = *mut c_void;
type Status = i32;
#[repr(C)]
#[derive(Default)]
struct Buffer {
    data: *mut u8,
    len: usize,
    capacity: usize,
}
type Free = unsafe extern "C" fn(*mut Buffer);
type Callback = unsafe extern "C" fn(Handle, Status, Buffer, Buffer);
struct Api {
    create: unsafe extern "C" fn(*const u8, usize, *mut Handle, *mut Buffer) -> Status,
    destroy: unsafe extern "C" fn(*mut Handle),
    metadata: unsafe extern "C" fn(Handle, *mut Buffer, *mut Buffer) -> Status,
    invoke: unsafe extern "C" fn(
        Handle,
        *const u8,
        usize,
        *const u8,
        usize,
        Callback,
        Handle,
        *mut Handle,
        *mut Buffer,
    ) -> Status,
    shutdown: unsafe extern "C" fn(
        Handle,
        Callback,
        Handle,
        *mut Handle,
        *mut Buffer,
    ) -> Status,
    release: unsafe extern "C" fn(*mut Handle),
    cancel: unsafe extern "C" fn(Handle),
    free: Free,
}
impl Api {
    fn load(path: &Path) -> Result<Self> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // Fixed installed sibling, checked before loading. Its dependencies can only
        // resolve beside that DLL or from System32. Keep it loaded for process lifetime
        // because completion callbacks execute on the library's worker threads.
        let module = unsafe {
            LoadLibraryExW(
                path.as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err("Cannot load the packaged CUA driver.");
        }
        macro_rules! export{($name:literal,$signature:ty)=>{{
            let raw=unsafe{GetProcAddress(module,concat!("cua_driver_",$name,"_v1\0").as_ptr())}.ok_or("Missing CUA ABI function.")?;
            unsafe{std::mem::transmute::<unsafe extern "system" fn()->isize,$signature>(raw)}
        }}}
        let compatible =
            export!("abi_is_compatible", unsafe extern "C" fn(u16, u16) -> bool);
        if !unsafe { compatible(1, 0) } {
            return Err("Incompatible CUA ABI.");
        }
        Ok(Self {
            create: export!(
                "create",
                unsafe extern "C" fn(
                    *const u8,
                    usize,
                    *mut Handle,
                    *mut Buffer,
                ) -> Status
            ),
            destroy: export!("destroy", unsafe extern "C" fn(*mut Handle)),
            metadata: export!(
                "metadata_json",
                unsafe extern "C" fn(Handle, *mut Buffer, *mut Buffer) -> Status
            ),
            invoke: export!(
                "invoke",
                unsafe extern "C" fn(
                    Handle,
                    *const u8,
                    usize,
                    *const u8,
                    usize,
                    Callback,
                    Handle,
                    *mut Handle,
                    *mut Buffer,
                ) -> Status
            ),
            shutdown: export!(
                "shutdown",
                unsafe extern "C" fn(
                    Handle,
                    Callback,
                    Handle,
                    *mut Handle,
                    *mut Buffer,
                ) -> Status
            ),
            release: export!("operation_release", unsafe extern "C" fn(*mut Handle)),
            cancel: export!("operation_cancel", unsafe extern "C" fn(Handle)),
            free: export!("buffer_free", Free),
        })
    }
}
fn json(buffer: &Buffer) -> Result<Value> {
    if buffer.len == 0 {
        return Ok(Value::Null);
    }
    if buffer.data.is_null()
        || buffer.len > buffer.capacity
        || buffer.len > 8 * 1024 * 1024
    {
        return Err("Invalid driver response.");
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(buffer.data, buffer.len) })
        .map_err(|_| "Invalid driver JSON.")
}
struct Completion {
    free: Free,
    reply: mpsc::Sender<Result<Value>>,
}
unsafe extern "C" fn finished(
    context: Handle,
    status: Status,
    mut out: Buffer,
    mut error: Buffer,
) {
    // The library invokes this callback exactly once for an accepted operation.
    let state = unsafe { Box::from_raw(context.cast::<Completion>()) };
    let result = if status == 0 {
        json(&out)
    } else {
        Err("Driver rejected the operation.")
    };
    unsafe {
        (state.free)(&mut out);
        (state.free)(&mut error);
    }
    let _ = state.reply.send(result);
}
pub(super) struct Driver {
    api: Api,
    handle: Handle,
}
impl Driver {
    pub fn create(dll: &Path, options: &Value) -> Result<Self> {
        let api = Api::load(dll)?;
        let input = serde_json::to_vec(options).map_err(|_| "Invalid driver options.")?;
        let mut handle = ptr::null_mut();
        let mut error = Buffer::default();
        let status =
            unsafe { (api.create)(input.as_ptr(), input.len(), &mut handle, &mut error) };
        unsafe { (api.free)(&mut error) };
        if status != 0 || handle.is_null() {
            return Err("Driver could not establish the bounded capability manifest.");
        }
        Ok(Self { api, handle })
    }
    pub fn metadata(&self) -> Result<Value> {
        let mut out = Buffer::default();
        let mut failure = Buffer::default();
        let status = unsafe { (self.api.metadata)(self.handle, &mut out, &mut failure) };
        let result = if status == 0 {
            json(&out)
        } else {
            Err("Driver metadata is unavailable.")
        };
        unsafe {
            (self.api.free)(&mut out);
            (self.api.free)(&mut failure);
        }
        result
    }
    pub fn invoke(
        &self,
        name: &str,
        params: &Value,
        stop: &Arc<AtomicBool>,
    ) -> Result<Value> {
        let data = serde_json::to_vec(params).map_err(|_| "Invalid driver arguments.")?;
        self.wait(Some((name, &data)), Some(stop))
    }
    pub fn shutdown(&mut self) -> Result<()> {
        self.wait(None, None).map(|_| ())
    }
    fn wait(
        &self,
        call: Option<(&str, &[u8])>,
        stop: Option<&Arc<AtomicBool>>,
    ) -> Result<Value> {
        let (send, recv) = mpsc::channel();
        let state = Box::into_raw(Box::new(Completion {
            free: self.api.free,
            reply: send,
        }));
        let mut op = ptr::null_mut();
        let mut out = Buffer::default();
        let status = unsafe {
            match call {
                Some((name, args)) => (self.api.invoke)(
                    self.handle,
                    name.as_ptr(),
                    name.len(),
                    args.as_ptr(),
                    args.len(),
                    finished,
                    state.cast(),
                    &mut op,
                    &mut out,
                ),
                None => (self.api.shutdown)(
                    self.handle,
                    finished,
                    state.cast(),
                    &mut op,
                    &mut out,
                ),
            }
        };
        unsafe { (self.api.free)(&mut out) };
        if status != 0 {
            // A rejected submission has no operation and no completion callback.
            unsafe {
                drop(Box::from_raw(state));
            }
            return Err("Driver could not start the operation.");
        }
        let start = Instant::now();
        let mut cancelled = None;
        let result = loop {
            match recv.recv_timeout(Duration::from_millis(25)) {
                Ok(result) => break result,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break Err("Driver completion was lost.");
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if let Some(time) = cancelled
                && Instant::now().duration_since(time) >= Duration::from_secs(2)
            {
                // No replacement may run after uncertain cleanup. The Windows job
                // supervisor owns this single-purpose process and sees its failure.
                std::process::exit(1);
            }
            if cancelled.is_none()
                && (start.elapsed() >= Duration::from_secs(8)
                    || stop.is_some_and(|s| s.load(Ordering::Acquire)))
            {
                unsafe { (self.api.cancel)(op) };
                cancelled = Some(Instant::now());
            }
        };
        unsafe { (self.api.release)(&mut op) };
        result
    }
}
impl Drop for Driver {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(&mut self.handle) };
    }
}
