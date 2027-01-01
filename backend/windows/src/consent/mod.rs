mod guide;
mod request;
mod window;
use crate::{
    dialog::LocalDialog,
    worker::protocol::{self, Result},
};
use request::State;
use serde_json::{Value, json};
use std::{
    io,
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use window::{Event, Recovery, Window};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
struct Lifetime {
    stopped: AtomicBool,
    heartbeat: Mutex<Option<Instant>>,
}
impl Lifetime {
    fn stop(&self) {
        if !self.stopped.swap(true, Ordering::SeqCst) {
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(2));
                std::process::exit(1)
            });
            let _ = protocol::write(&json!({"method":"consent/stopped","params":{}}));
        }
    }
    fn send(&self, value: &Value) -> Result<()> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err("Access stopped".into());
        }
        protocol::write(value)
    }
    fn touch(&self) -> Result<()> {
        let mut last = self.heartbeat.lock().map_err(|_| "Consent unavailable")?;
        if self.stopped.load(Ordering::SeqCst)
            || last.is_some_and(|t| t.elapsed() > Duration::from_secs(5))
        {
            return Err("Consent expired".into());
        }
        *last = Some(Instant::now());
        Ok(())
    }
}
enum Decision {
    Local(String),
    Unavailable,
}
fn interactive(mut state: State, initialized: i32, life: Arc<Lifetime>) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let previous = unsafe { GetForegroundWindow() };
    let window = Window::new(&state)?;
    // Window creation established this thread's message queue. Wake the UI as
    // soon as a permit check or guide arrives, even when no frame is animating.
    let owner = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let mut mark: Option<guide::Guide> = None;
    state.inventory()?;
    // The permit monitor and the current command can each have one check in flight.
    // Each check needs its own reply. Stop if both queue slots are already full.
    let (checks, requests) = mpsc::sync_channel(2);
    let stop = life.clone();
    let session_deadline = state.session_deadline;
    let consent_deadline = state.consent_deadline;
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(250));
            let last = stop.heartbeat.lock().ok().map(|t| *t);
            let now = Instant::now();
            if now >= session_deadline
                || last.is_none()
                || match last.flatten() {
                    Some(t) => now.duration_since(t) > Duration::from_secs(5),
                    None => now >= consent_deadline,
                }
            {
                stop.stop();
                break;
            }
            if stop.stopped.load(Ordering::SeqCst) {
                break;
            }
        }
    });
    life.send(&json!({"id":initialized,"result":{"protocol":1}}))?;
    let stop = life.clone();
    thread::spawn(move || {
        let mut reader = io::stdin().lock();
        let mut sequence = initialized;
        while let Ok(Some(message)) = protocol::read(&mut reader, &mut sequence, 8192) {
            if !matches!(
                message.method.as_str(),
                "check" | "target" | "point" | "highlight" | "feedback"
            ) || message.method == "check"
                && protocol::keys(&message.params, &[]).is_err()
                || checks.try_send(message).is_err()
                || unsafe { PostThreadMessageW(owner, WM_NULL, 0, 0) } == 0
            {
                break;
            }
        }
        stop.stop();
    });
    let (local, actions) = mpsc::channel();
    let fail = local.clone();
    let automatic = state.chat_computer.is_some();
    let mut dialog = if automatic {
        let target = state.start_chat()?;
        life.touch()?;
        life.send(&json!({"method":"consent/selected","params":{"target":target}}))?;
        None
    } else {
        LocalDialog::create(
            windows::Win32::Foundation::HWND(window.hwnd),
            &crate::installation::data_directory()?.join("WebView2.LocalUI"),
            move |v| {
                let _ = local.send(Decision::Local(v));
            },
            move || {
                let _ = fail.send(Decision::Unavailable);
            },
        )
        .ok()
    };
    let mut recovery = None;
    let mut presented = false;
    let mut page = Value::Null;
    let opened = Instant::now();
    let mut next = opened;
    if let Some(d) = &dialog {
        d.resize(window.bounds()?)?;
        d.show(true)?
    }
    while !life.stopped.load(Ordering::SeqCst) {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if recovery.is_some()
                    && msg.message == WM_KEYDOWN
                    && matches!(msg.wParam, 9 | 13)
                    && IsDialogMessageW(window.hwnd, &msg) != 0
                {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let mut local = Vec::new();
        let mut refresh = false;
        for e in window::events() {
            match e {
                Event::Stop => return Ok(()),
                Event::Display if state.whole => return Ok(()),
                Event::Destroyed(h) if state.destroyed(h) => return Ok(()),
                Event::Command(id, h) => {
                    if let Some(r) = &recovery {
                        if let Some(action) = Recovery::action(r, id, h, &state) {
                            local.push(action)
                        }
                        refresh = true;
                    }
                }
                Event::Resize => {
                    if let Some(d) = &dialog {
                        d.resize(window.bounds()?)?;
                    }
                    refresh = true;
                }
                _ => {}
            }
        }
        let mut failed = false;
        for e in actions.try_iter() {
            match e {
                Decision::Local(v) if dialog.is_some() => local.push(v),
                Decision::Unavailable => failed = true,
                _ => {}
            }
        }
        if let Some(d) = &dialog {
            presented |= d.has_presented();
            failed |= !presented && opened.elapsed() >= Duration::from_secs(10);
        }
        if failed && (presented || state.active) {
            return Ok(());
        }
        if failed {
            dialog.take();
        }
        if !automatic && dialog.is_none() && recovery.is_none() {
            recovery = Some(Recovery::new(&window, &state)?);
            refresh = true;
        }
        for action in local {
            if action == "stop" {
                return Ok(());
            }
            if let Some(target) = state.select(&action)? {
                window.title(&state);
                window.share(&state, previous, dialog.is_some())?;
                life.touch()?;
                life.send(
                    &json!({"method":"consent/selected","params":{"target":target}}),
                )?;
                refresh = true;
            }
        }
        if mark.as_mut().is_some_and(|m| !m.tick()) {
            mark = None
        }
        while let Ok(request) = requests.try_recv() {
            if !state.active {
                return Ok(());
            }
            state.check()?;
            life.touch()?;
            let result = if request.method == "check" {
                json!({"ready":true})
            } else if request.method == "target" {
                drop(mark.take());
                state.chat_target(&request.params)?
            } else {
                mark = guide::Guide::show(
                    &state,
                    &request.method,
                    request.params,
                    mark.as_ref(),
                );
                json!({"effect":if mark.is_some() {"confirmed"}else{"refused"}})
            };
            life.send(&json!({"id":request.id,"result":result}))?;
        }
        let now = Instant::now();
        if now >= next || refresh {
            state.check()?;
            let current = if automatic {
                Value::Null
            } else {
                state.present()
            };
            if !automatic && (refresh || current != page) {
                if let Some(r) = &recovery {
                    r.present(&window, &state, &current)?;
                } else if let Some(d) = &dialog {
                    d.present(&current)?;
                }
                page = current;
            }
            next = now + Duration::from_millis(250);
        }
        let wait_ms = if mark.as_ref().is_some_and(guide::Guide::animating) {
            8
        } else {
            80
        };
        // Always service Stop, lock and session notifications before requests.
        unsafe {
            MsgWaitForMultipleObjectsEx(
                0,
                null_mut(),
                wait_ms,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
    Ok(())
}
pub fn run() -> Result<i32> {
    if std::env::args_os().len() != 1 || !protocol::piped() {
        return Ok(2);
    }
    let initialized = Arc::new(AtomicBool::new(false));
    let ready = initialized.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(5));
        if !ready.load(Ordering::SeqCst) {
            std::process::exit(1)
        }
    });
    let _lease = crate::installation::open()?;
    let mut sequence = 0;
    let message = protocol::read(&mut io::stdin().lock(), &mut sequence, 8192)?
        .ok_or("Initial consent request missing")?;
    if message.method != "initialize" {
        return Err("Initialize consent first".into());
    }
    let state = State::parse(message.params)?;
    initialized.store(true, Ordering::SeqCst);
    let life = Arc::new(Lifetime {
        stopped: AtomicBool::new(false),
        heartbeat: Mutex::new(None),
    });
    let result = interactive(state, message.id, life.clone());
    life.stop();
    result.map(|()| 0)
}
