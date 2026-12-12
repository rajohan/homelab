mod authenticator;
mod chrome;
mod clipboard;
mod composition;
mod context;
mod controls;
mod desktop;
mod download;
mod embed;
mod fields;
mod inspector;
mod links;
mod menu;
mod operator;
mod page;
mod preview;
mod problems;
mod readable;
mod runtime;
mod scroll;
mod session;
mod shortcuts;
pub mod surface;
mod upload;
mod verification;
mod viewport;
mod window;

use crate::installation;
pub use desktop::{DesktopSession, ready_desktop};
use page::Result;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal},
    sync::mpsc,
    thread,
};
use windows::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::WindowsAndMessaging::*,
};
fn line(input: &mut impl BufRead, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let chunk = input.fill_buf()?;
        if chunk.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        let delimiter = chunk.iter().position(|b| *b == b'\n');
        let count = delimiter.unwrap_or(chunk.len());
        if count > max - line.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Browser request too large",
            ));
        }
        line.extend_from_slice(&chunk[..count]);
        input.consume(count + usize::from(delimiter.is_some()));
        if delimiter.is_some() {
            return Ok(Some(line));
        }
    }
}
fn pump() -> bool {
    let mut msg = MSG::default();
    // Continuous window messages must not starve the companion pipe or its deadlines.
    for _ in 0..64 {
        if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            break;
        }
        if msg.message == WM_QUIT {
            return false;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}
fn serve(desktop: DesktopSession) -> Result<()> {
    let _lease = installation::open()?;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let _apartment = Apartment;
    let changes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let host = session::Session::new(desktop, changes.clone())?;
    let (tx, rx) = mpsc::sync_channel(4);
    let ui = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut sequence = 0u64;
        while let Ok(Some(bytes)) = line(&mut input, 192 * 1024 / 3 * 4 + 1024) {
            let Ok(cmd) = serde_json::from_slice::<Value>(&bytes) else {
                break;
            };
            if let Some(method) = cmd.get("method") {
                let Some(method) = method.as_str().filter(|s| s.len() <= 32) else {
                    break;
                };
                let Some(id) = cmd["id"].as_u64().filter(|v| *v > sequence) else {
                    break;
                };
                if !cmd["params"].is_object()
                    || (bytes.len() > 65536 && method != "uploadPart")
                {
                    break;
                }
                if method == "control"
                    || method == "verificationChanged"
                    || method == "workspace" && cmd["params"].get("input").is_some()
                {
                    changes.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                }
                sequence = id;
            } else if bytes.len() > 512 || !cmd["id"].is_string() {
                break;
            }
            let queued = std::time::Instant::now();
            let version = changes.load(std::sync::atomic::Ordering::Acquire);
            if tx.send((cmd, queued, version)).is_err() {
                break;
            }
            // Wake the UI for pipe input instead of waiting for the next idle tick.
            unsafe {
                let _ = PostThreadMessageW(
                    ui,
                    WM_NULL,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        changes.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    });
    let driver = std::rc::Rc::new(std::cell::RefCell::new(host));
    let owner = std::rc::Rc::downgrade(&driver);
    let done = std::rc::Rc::new(std::cell::Cell::new(None));
    let result = done.clone();
    let step = move |host: &mut session::Session| -> Result<bool> {
        if host.stopped.get() {
            return Ok(false);
        }
        match rx.try_recv() {
            Ok((cmd, queued, version)) => {
                if let Some(method) = cmd["method"].as_str() {
                    let result = match host.dispatch(
                        method,
                        &cmd["params"],
                        queued,
                        version,
                    ) {
                        Ok(result) => json!({"id":cmd["id"],"result":result}),
                        Err(_) => {
                            json!({"id":cmd["id"],"error":{"code":-32602,"message":"Browser action unavailable."}})
                        }
                    };
                    session::write(&result)?;
                } else {
                    host.reply(&cmd)?;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => return Ok(false),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        host.tick()?;
        Ok(!host.stopped.get())
    };
    let step = std::rc::Rc::new(step);
    let tick = step.clone();
    driver.borrow().window.frame.during_drag(move || {
        if let Some(session) = owner.upgrade()
            && let Ok(mut host) = session.try_borrow_mut()
            && !host.stopped.get()
            && let Some(outcome) = match tick(&mut host) {
                Ok(true) => None,
                Ok(false) => Some(Ok(())),
                Err(e) => Some(Err(e)),
            }
        {
            host.stopped.set(true);
            result.set(Some(outcome));
        }
    });
    while pump() {
        if let Some(outcome) = done.take() {
            return outcome;
        }
        if !step(&mut driver.borrow_mut())? {
            break;
        }
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 25, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 1 && args[0] == "--prune-profiles" && !io::stdin().is_terminal() {
        let bytes = line(&mut io::stdin().lock(), 4096)?.ok_or("Missing profile list")?;
        return runtime::prune(&serde_json::from_slice(&bytes)?);
    }
    let desktop = ready_desktop()?;
    if args.len() == 1 && args[0] == "--available" {
        runtime::engine()?;
        return Ok(());
    }
    if !args.is_empty() || io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err("Expected private browser channel".into());
    }
    serve(desktop)
}
